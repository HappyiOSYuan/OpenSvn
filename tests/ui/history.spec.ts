import { test, expect } from "./fixtures";

test("UI-17 历史页文件列表：默认能看到多于 5 行，向下拖动分隔条后行数增加", async ({ openScenario }) => {
  const page = await openScenario("history-diff");
  // r4801 在假数据里有 14 个文件（其他修订最多 4 个）
  await page.getByText("结算批次任务增加按渠道并行执行开关").first().click();
  const rows = page.locator(".h2-files .h2-tr");
  await expect(rows).toHaveCount(14);
  const visible = async () =>
    rows.evaluateAll((els) => {
      const box = els[0].parentElement!.getBoundingClientRect();
      return els.filter((el) => el.getBoundingClientRect().bottom <= box.bottom + 1).length;
    });
  const before = await visible();
  expect(before).toBeGreaterThan(5);
  const grip = page.locator(".h2-grip-bar");
  const b = (await grip.boundingBox())!;
  await page.mouse.move(b.x + b.width / 2, b.y + 4);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2, b.y + 4 + 60, { steps: 5 });
  await page.mouse.up();
  expect(await visible()).toBeGreaterThan(before);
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
