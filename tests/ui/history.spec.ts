import { test, expect } from "./fixtures";

async function openLongRevision(openScenario: (name: string) => Promise<import("@playwright/test").Page>) {
  const page = await openScenario("history-diff");
  // r4801 在假数据里有 14 个文件（其他修订最多 4 个）
  await page.getByText("结算批次任务增加按渠道并行执行开关").first().click();
  await expect(page.locator(".h2-files .h2-tr")).toHaveCount(14);
  return page;
}
// 每条只拖一次、从默认高度开始：在测试里紧接着连拖两次，第二次偶尔不生效（真人操作不会这么快），会让测试时好时坏
async function dragGrip(page: import("@playwright/test").Page, dy: number) {
  const b = (await page.locator(".h2-grip-bar").boundingBox())!;
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2 + dy, { steps: 6 });
  await page.mouse.up();
}
const filesHeight = (page: import("@playwright/test").Page) => page.locator(".h2-files").evaluate((el) => el.getBoundingClientRect().height);

test("UI-17 历史页文件列表：默认能看到多于 5 行", async ({ openScenario }) => {
  const page = await openLongRevision(openScenario);
  const visible = await page.locator(".h2-files .h2-tr").evaluateAll((els) => {
    const box = els[0].parentElement!.getBoundingClientRect();
    return els.filter((el) => el.getBoundingClientRect().bottom <= box.bottom + 1).length;
  });
  expect(visible).toBeGreaterThan(5);
});

test("UI-17b 历史页文件列表：分隔条往上拖变矮", async ({ openScenario }) => {
  const page = await openLongRevision(openScenario);
  const h0 = await filesHeight(page);
  await dragGrip(page, -60);
  await expect.poll(() => filesHeight(page)).toBeLessThan(h0 - 30);
});

test("UI-17c 历史页文件列表：分隔条往下拖变高", async ({ openScenario }) => {
  const page = await openLongRevision(openScenario);
  const h0 = await filesHeight(page);
  await dragGrip(page, 60);
  await expect.poll(() => filesHeight(page)).toBeGreaterThan(h0 + 30);
});

test("UI-18 历史页一次加载 30 条：滚到底后条数增加", async ({ openScenario }) => {
  const page = await openScenario("history");
  const items = page.locator(".h2-log .h2-lg:not(.inc):not(.sk-row)");
  await expect(items.first()).toBeVisible();
  const first = await items.count();
  expect(first).toBe(30);
  await page.locator(".h2-scroll").evaluate((el) => (el.scrollTop = el.scrollHeight));
  await expect.poll(() => items.count()).toBeGreaterThan(first);
});
