import { test, expect } from "./fixtures";

test("UI-03 更新：点更新后看到进度，结束后出现已更新的结果", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await page.getByRole("button", { name: "更新", exact: true }).click();
  await page.getByRole("button", { name: /^更新到 r\d+$/ }).click();
  await expect(page.getByText(/正在更新/).first()).toBeVisible();
  await expect(page.getByText(/已更新到 r\d+/).first()).toBeVisible();
  await expect(page.getByText(/正在更新/)).toHaveCount(0);
});

test("UI-04 还原并能找回：还原改动文件后它离开变更列表，时光机里有快照", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  const file = "RefundQuotaValidator.java";
  await expect(page.getByText(file).first()).toBeVisible();
  await page.getByText(file).first().click();
  await page.getByRole("button", { name: "还原", exact: true }).click();
  await page.getByRole("button", { name: "还原", exact: true }).last().click();
  await expect(page.getByText(file)).toHaveCount(0);
  await page.getByRole("button", { name: "在时光机里看" }).click();
  await expect(page.getByText(/还原 1 个文件/).first()).toBeVisible();
});

test("UI-70 工作区没有改动时说明只显示改动文件，「查看全部文件」切到全部文件页签", async ({ openScenario }) => {
  const page = await openScenario("ws-clean");
  await expect(page.getByText("这里只显示改动过的文件")).toBeVisible();
  await page.getByRole("button", { name: "查看全部文件" }).click();
  await expect(page.getByRole("tab", { name: "全部文件" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("tree", { name: "全部文件" }).getByRole("treeitem").first()).toBeVisible();
});

test("UI-75 图片对比里「用默认应用打开」失败时显示原因", async ({ openScenario }) => {
  const page = await openScenario("ex-img-psd");
  await page.evaluate(() => void ((window as unknown as { opensvn: { openPath(): Promise<string> } }).opensvn.openPath = async () => "文件不存在或无法读取"));
  await page.getByRole("button", { name: "用默认应用打开" }).first().click();
  await expect(page.getByText("没能打开").first()).toBeVisible();
  await expect(page.getByText("文件不存在或无法读取").first()).toBeVisible();
});
