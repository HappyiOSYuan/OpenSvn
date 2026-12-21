import { test, expect } from "./fixtures";

test("UI-08 按分组提交：只提交一个分组，这组文件离开列表，其他分组的文件还在", async ({ openScenario }) => {
  const page = await openScenario("cl-groups");
  await page.getByRole("button", { name: /^提交 \d+$/ }).first().click();
  const fee = page.getByRole("group", { name: /^分组 重构费率计算/ });
  const refund = page.getByRole("group", { name: /^分组 退款对账任务/ });
  await expect(fee.getByText("ClearingRuleService.java")).toBeVisible();
  await expect(refund.getByText("RefundReconcileJob.java")).toBeVisible();
  await fee.getByRole("button", { name: "只提交这组" }).click();
  await page.locator("textarea.cm-ta").fill("重构费率计算：统一取整");
  await page.getByRole("button", { name: /^提交 \d+ 个文件$/ }).click();
  await expect(page.getByText(/已提交 r\d+/).first()).toBeVisible();
  // 回到工作区：这组的文件已经提交走了，另一组的文件还在
  await page.getByRole("button", { name: /^工作区 \d+$/ }).click();
  await expect(page.getByText("RefundReconcileJob.java").first()).toBeVisible();
  await expect(page.getByText("ClearingRuleService.java")).toHaveCount(0);
});

test("UI-09 新建分组并移入文件：分组出现，文件显示在里面", async ({ openScenario }) => {
  const page = await openScenario("cl-groups");
  await page.getByRole("button", { name: /^提交 \d+$/ }).first().click();
  await page.getByRole("button", { name: "新建分组" }).click();
  // 场景里已经有空分组「接口联调」（src/mock/clData.ts），用新名字；重名提示另见 UI-09b
  await expect(page.getByRole("group", { name: /^分组 灰度发布/ })).toHaveCount(0);
  await page.getByRole("textbox", { name: "分组名称" }).fill("灰度发布");
  await page.getByRole("button", { name: "确定（Enter）" }).click();
  await expect(page.getByRole("textbox", { name: "分组名称" })).toHaveCount(0);
  const box = page.getByRole("group", { name: /^分组 灰度发布/ });
  await expect(box).toBeVisible();
  const row = page.locator(".cm-tr.file").filter({ hasText: "pom.xml" });
  const from = await row.boundingBox();
  const to = await box.boundingBox();
  if (!from || !to) throw new Error("拖动的起点或终点不在页面上");
  await page.mouse.move(from.x + 80, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(from.x + 80, from.y + from.height / 2 - 20, { steps: 4 });
  await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2, { steps: 12 });
  await page.mouse.up();
  await expect(box.getByText("pom.xml")).toBeVisible();
  await expect(box.locator("[data-ct]")).toHaveText("1");
});

test("UI-09b 新建分组重名：提示已有同名分组，输入框留着改名", async ({ openScenario }) => {
  const page = await openScenario("cl-groups");
  await page.getByRole("button", { name: /^提交 \d+$/ }).first().click();
  await page.getByRole("button", { name: "新建分组" }).click();
  const input = page.getByRole("textbox", { name: "分组名称" });
  await input.fill("接口联调");
  await page.getByRole("button", { name: "确定（Enter）" }).click();
  await expect(page.getByRole("alert").filter({ hasText: "已经有叫「接口联调」的分组" })).toBeVisible();
  await expect(input).toBeVisible();
  await input.fill("接口联调二期");
  await input.press("Enter");
  await expect(input).toHaveCount(0);
  await expect(page.getByRole("group", { name: /^分组 接口联调二期/ })).toBeVisible();
});

test("UI-19 右键移到分组：右键不在分组里的文件选已有分组，文件进入该分组；再右键选移出分组，文件离开", async ({ openScenario }) => {
  const page = await openScenario("cl-groups");
  await page.getByRole("button", { name: /^提交 \d+$/ }).first().click();
  const box = page.getByRole("group", { name: /^分组 接口联调/ });
  await expect(box.getByText("pom.xml")).toHaveCount(0);
  await page.locator(".cm-tr.file").filter({ hasText: "pom.xml" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "移到分组…" }).click();
  await page.locator(".pk-pop").getByRole("button", { name: /接口联调/ }).click();
  await expect(box.getByText("pom.xml")).toBeVisible();
  await expect(box.locator("[data-ct]")).toHaveText("1");
  await box.locator(".cm-tr.file").filter({ hasText: "pom.xml" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "移出分组" }).click();
  await expect(box.getByText("pom.xml")).toHaveCount(0);
  await expect(page.getByText("pom.xml").first()).toBeVisible();
});
