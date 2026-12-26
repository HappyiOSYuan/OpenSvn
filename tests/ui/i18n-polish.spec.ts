import { expect, test } from "./fixtures";
import type { Locator, Page } from "@playwright/test";
import { expectNoTruncation } from "./truncation";

/** Right edge of each button past the nearest ancestor that clips it (0 when it fits). */
const overhang = (page: Page, selector: string) =>
  page.locator(selector).evaluateAll((buttons) =>
    buttons.map((b) => {
      let p = b.parentElement;
      while (p && getComputedStyle(p).overflowX === "visible") p = p.parentElement;
      return p ? Math.max(0, Math.round(b.getBoundingClientRect().right - p.getBoundingClientRect().right)) : 0;
    }),
  );

for (const [id, scenario] of [["UI-257", "srv-local"], ["UI-258", "srv-remote"]] as const) {
  test(`${id} 节点概览的仓库表不裁掉右侧的导出按钮（${scenario}）`, async ({ openScenario }) => {
    const page = await openScenario(scenario);
    await expect(page.locator(".sv-repos .tbl .btn").first()).toBeVisible();
    for (const width of [1280, 960, 1100]) {
      await page.setViewportSize({ width, height: width < 1280 ? 600 : 800 });
      await expect.poll(async () => Math.max(...(await overhang(page, ".sv-repos .tbl td:last-child .btn")))).toBe(0);
    }
  });
}

test("UI-259 切换语言后分段控件的滑块跟着文字走", async ({ openScenario }) => {
  const page = await openScenario("files");
  const seg = page.locator(".vseg").first();
  const gap = () =>
    seg.evaluate((root) => {
      const knob = root.querySelector(".knob")!.getBoundingClientRect();
      const on = root.querySelector("button.on")!.getBoundingClientRect();
      return Math.max(Math.abs(knob.left - on.left), Math.abs(knob.width - on.width));
    });
  await expect.poll(gap).toBeLessThan(1.5);
  const before = (await seg.locator("button.on").boundingBox())!.width;
  await page.evaluate(() => window.opensvn!.lang!.set("en"));
  await expect(seg).toContainText("Changes");
  expect((await seg.locator("button.on").boundingBox())!.width).not.toBe(before);
  await expect.poll(gap).toBeLessThan(1.5);
});

test("UI-260 时光机里只带数量的快照标题跟着当前语言走", async ({ openScenario }) => {
  const page = await openScenario("tm-list");
  const titles = page.locator(".snap .t1 > .trunc");
  await expect(titles.filter({ hasText: /^还原 \d+ 个文件$/ }).first()).toBeVisible();
  await page.evaluate(() => window.opensvn!.lang!.set("en"));
  await expect(titles.filter({ hasText: /^Revert \d+ files?$/ }).first()).toBeVisible();
});

test("UI-261 英文权限表选中用户后，两个尺寸所有列都放得下", async ({ openScenario }) => {
  const page = await openScenario("srv-acl-user", { lang: "en" });
  await expect(page.locator(".mx th.me").first()).toBeVisible();
  for (const [width, height] of [[1280, 800], [960, 600]] as const) {
    await page.setViewportSize({ width, height });
    await expect.poll(() => page.locator(".acl-scroll").evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(0);
  }
});

test("UI-262 文件表里只有本地时间的行，「本地」和时间之间有空格", async ({ openScenario }) => {
  const page = await openScenario("files");
  const cell = page.locator(".ftbl .fr").filter({ hasText: "settings.local.xml" }).locator(".fc-date");
  await expect.poll(() => cell.textContent()).toMatch(/^本地 \S/);
  await page.evaluate(() => window.opensvn!.lang!.set("en"));
  await expect.poll(() => cell.textContent()).toMatch(/^Local \S/);
});

const setLang = (page: Page, lang: "zh" | "en") => page.evaluate((l) => window.opensvn!.lang!.set(l), lang);
/** The menu stays inside the 1280×800 window after its texts change length. */
const expectInViewport = async (menu: Locator) => {
  const box = (await menu.first().boundingBox())!;
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.y).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width).toBeLessThanOrEqual(1280);
  expect(box.y + box.height).toBeLessThanOrEqual(800);
};

test("UI-291 已弹出的状态舱结果，切换语言后立即跟着变，不消失", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await page.getByRole("button", { name: /^(更新|Update)$/ }).click();
  await page.getByRole("button", { name: /^(更新到|Update to) r\d+$/ }).click();
  const pod = page.locator(".pod");
  await expect(pod).toContainText(/已更新到 r\d+/);
  await setLang(page, "en");
  await expect(pod).toContainText(/Updated to r\d+/);
  await expect(pod).not.toContainText("已更新到");
  await expectNoTruncation(page, ".pod");
  await setLang(page, "zh");
  await expect(pod).toContainText(/已更新到 r\d+/);
});

test("UI-292 已打开的右键菜单，切换语言后菜单项立即跟着变", async ({ openScenario }) => {
  const page = await openScenario("ws");
  await page.locator(".wcs .wc-row:not(.rb-sec .wc-row)").first().click({ button: "right" });
  const menu = page.locator(".ctx-menu");
  await expect(menu.getByRole("menuitem", { name: "从列表移除" })).toBeVisible();
  await setLang(page, "en");
  await expect(menu.getByRole("menuitem", { name: "Remove from list" })).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: "从列表移除" })).toHaveCount(0);
  await expectInViewport(menu);
  await setLang(page, "zh");
  await expect(menu.getByRole("menuitem", { name: "从列表移除" })).toBeVisible();
});

test("UI-293 已打开的工作区「更多」菜单，切换语言后立即跟着变", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await page.getByRole("button", { name: "更多", exact: true }).click();
  const more = page.locator(".ws-menu");
  await expect(more).toContainText("在仓库里浏览");
  await setLang(page, "en");
  await expect(more).toContainText("Browse in repository");
  await expect(more).not.toContainText("在仓库里浏览");
  await expectInViewport(more);
  await setLang(page, "zh");
  await expect(more).toContainText("在仓库里浏览");
});

test("UI-294 已打开的全部文件菜单，切换语言后立即跟着变", async ({ openScenario }) => {
  const page = await openScenario("files");
  await page.locator(".ftbl .fr").filter({ hasText: "settings.local.xml" }).click({ button: "right" });
  const menu = page.locator(".fmenu").first();
  await expect(menu.getByRole("menuitem", { name: /复制路径/ })).toBeVisible();
  await setLang(page, "en");
  await expect(menu.getByRole("menuitem", { name: /Copy path/ })).toBeVisible();
  await expectInViewport(menu);
  await setLang(page, "zh");
  await expect(menu.getByRole("menuitem", { name: /复制路径/ })).toBeVisible();
});

test("UI-295 已弹出的问题单提示，切换语言后立即跟着变", async ({ openScenario }) => {
  const page = await openScenario("ah-is-hover");
  const tip = page.locator(".ah-itip");
  // The scenario's repository rule is answered "none" by an earlier mock, so give the page a rule of its own.
  await page.evaluate(async () => {
    const app = (document.querySelector("#app") as any).__vue_app__;
    const stores = app.config.globalProperties.$pinia._s;
    await stores.get("access").saveManual(stores.get("workspace").currentPath, { format: "prefix", prefix: "SETTLE", url: "https://tracker.yunhe-tech.cn/browse/%BUGID%" });
  });
  const link = page.locator(".h2-msg .iss").first();
  await expect(link).toBeVisible();
  await link.hover();
  await expect(tip).toContainText("在浏览器里打开");
  await setLang(page, "en");
  await expect(tip).toContainText(/Open .+ in the browser/);
  await expect(tip).not.toContainText("在浏览器里打开");
  await setLang(page, "zh");
  await expect(tip).toContainText("在浏览器里打开");
});

test("UI-263 服务端地址框的「局域网」不折行，两个地址左侧对齐", async ({ openScenario }) => {
  const page = await openScenario("srv-local");
  const label = page.locator(".addr-r .k", { hasText: "局域网" });
  await expect(label).toBeVisible();
  for (const size of [{ width: 1280, height: 800 }, { width: 960, height: 600 }]) {
    await page.setViewportSize(size);
    const fit = () =>
      label.evaluate((el) => {
        const range = document.createRange();
        range.selectNodeContents(el);
        const box = el.getBoundingClientRect();
        const text = [...range.getClientRects()];
        return { lines: new Set(text.map((r) => Math.round(r.top))).size, inside: text.every((r) => r.left >= box.left - 0.5 && r.right <= box.right + 0.5 && r.top >= box.top - 0.5 && r.bottom <= box.bottom + 0.5) };
      });
    await expect.poll(fit).toEqual({ lines: 1, inside: true });
    const lefts = await page.locator(".addr-r .v").evaluateAll((all) => all.map((e) => Math.round(e.getBoundingClientRect().left)));
    expect(new Set(lefts).size).toBe(1);
  }
});
