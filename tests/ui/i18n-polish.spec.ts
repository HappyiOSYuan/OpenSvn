import { expect, test } from "./fixtures";
import type { Page } from "@playwright/test";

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
