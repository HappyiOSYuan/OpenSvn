import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";

const banner = (page: Page) => page.locator("[data-sched] .ds-banner");
const dialog = (page: Page, name: string) => page.getByRole("dialog", { name });

test("UI-80 服务器定时备份：展开设置，预览改动后安装，变为正常", async ({ openScenario }) => {
  const page = await openScenario("srv-sched-none");
  await expect(page.locator("[data-sched]")).toHaveCount(0);
  await page.getByRole("button", { name: "由服务器执行" }).click();
  await expect(banner(page)).toContainText("尚未在服务器上安装定时任务");
  await page.getByRole("button", { name: "预览改动并安装…" }).click();
  const box = dialog(page, "安装服务器定时备份前确认");
  await expect(box.locator(".ds-code .add")).toContainText(["# OPENSVN-BACKUP root=/srv/svn", "backup.sh"]);
  await box.getByRole("button", { name: "脚本" }).click();
  await expect(box.locator(".ds-code")).toContainText("#!/bin/sh");
  await box.getByRole("button", { name: "确认安装到服务器" }).click();
  await expect(banner(page)).toContainText("服务器定时备份已启用");
  await expect(banner(page)).toContainText("服务器时间");
  await page.getByLabel("服务器备份时间").fill("04:30");
  await expect(page.getByText("设置已改，尚未同步")).toBeVisible();
  await page.getByRole("button", { name: "放弃" }).click();
  await expect(page.getByText("设置已改，尚未同步")).toHaveCount(0);
});

test("UI-81 服务器定时备份：部分失败默认展开，能筛选，原因能看全", async ({ openScenario }) => {
  const page = await openScenario("srv-sched-partial");
  await expect(banner(page)).toContainText("上次备份有 2 个仓库失败（6 个成功）");
  await page.getByRole("button", { name: "失败 2" }).click();
  await expect(page.locator(".run-res-row")).toHaveCount(2);
  await expect(page.locator(".run-res-row").first()).toContainText("Permission denied");
  await expect(page.getByRole("button", { name: "复制原因" }).first()).toBeVisible();
  await page.getByRole("button", { name: "看日志" }).click();
  await dialog(page, "服务器定时备份日志").getByLabel("只看失败记录").check();
  await expect(dialog(page, "服务器定时备份日志").locator(".ds-log span")).toHaveCount(1);
});

test("UI-82 服务器定时备份：需要更新列出原因，预览并更新后恢复正常", async ({ openScenario }) => {
  const page = await openScenario("srv-sched-stale");
  await expect(banner(page)).toContainText("备份目录变了；脚本有新版本或被改过");
  await page.getByRole("button", { name: "预览改动并更新…" }).click();
  const box = dialog(page, "更新服务器定时备份前确认");
  await expect(box.locator(".ds-code .del")).not.toHaveCount(0);
  await box.getByRole("button", { name: "确认更新到服务器" }).click();
  await expect(banner(page)).toContainText("服务器定时备份已启用");
});

test("UI-83 服务器定时备份：没有 cron 时不给表单，可以切回", async ({ openScenario }) => {
  const page = await openScenario("srv-sched-nocron");
  await page.getByRole("button", { name: "由服务器执行" }).click();
  await expect(banner(page)).toContainText("没有安装定时任务服务");
  await expect(page.getByLabel("服务器备份时间")).toHaveCount(0);
  await page.getByRole("button", { name: "切回由这台电脑执行" }).click();
  await expect(page.locator("[data-sched]")).toHaveCount(0);
  await expect(page.getByText("只在 OpenSvn 运行时生效")).toBeVisible();
});

test("UI-84 服务器定时备份：切回这台电脑要走停用确认", async ({ openScenario }) => {
  const page = await openScenario("srv-sched-ok");
  await page.getByRole("button", { name: "由这台电脑执行" }).click();
  const box = dialog(page, "停用服务器定时备份？");
  await expect(box).toContainText("已有备份会完整保留");
  await box.getByRole("button", { name: "取消" }).click();
  await expect(banner(page)).toContainText("服务器定时备份已启用");
  await page.getByRole("button", { name: "停用…" }).click();
  await box.getByRole("button", { name: "确认停用" }).click();
  await expect(page.locator("[data-sched]")).toHaveCount(0);
  await expect(page.locator(".pod")).toContainText("已停用服务器定时备份");
});

test("UI-85 试跑：离开页面后状态舱还在，取消后不算失败", async ({ openScenario }) => {
  const page = await openScenario("srv-sched-ok-slow");
  await page.getByRole("button", { name: "试跑一次" }).click();
  await expect(banner(page)).toContainText("正在服务器上试跑定时备份");
  const pod = page.locator(".pod");
  await expect(pod.getByText("正在试跑服务器备份")).toHaveCount(0);
  await page.getByRole("button", { name: "概况", exact: true }).click();
  await expect(pod).toContainText("正在试跑服务器备份");
  await expect(pod).toContainText(/\d+ \/ \d+ 个仓库/);
  await pod.getByRole("button", { name: "取消" }).click();
  await expect(pod).toContainText("已取消试跑");
  await expect(page.getByText("试跑没有完成")).toHaveCount(0);
});

test("UI-86 本机节点没有服务器选项", async ({ openScenario }) => {
  const page = await openScenario("srv-bak");
  await expect(page.getByText("本机节点由这台电脑执行")).toBeVisible();
  await expect(page.getByRole("button", { name: "由服务器执行" })).toHaveCount(0);
});

test("UI-87 导出：选位置开始，完成后能在访达中显示", async ({ openScenario }) => {
  const page = await openScenario("srv-dump-local");
  await page.getByRole("button", { name: "导出仓库 team-docs" }).click();
  const box = dialog(page, "导出仓库 team-docs");
  await expect(box.getByLabel("保存到", { exact: true })).toHaveValue(/team-docs\.dump$/);
  await box.getByRole("button", { name: "指定一段版本" }).click();
  await box.getByLabel("起始版本号").fill("5");
  await expect(box).toContainText("不能单独导入");
  await box.getByRole("button", { name: "开始导出" }).click();
  await expect(box).toContainText("仓库导出完成");
  await expect(box).toContainText("引用了更早的版本");
  await expect(box.getByRole("button", { name: /中显示/ })).toBeVisible();
});

test("UI-88 导出：文件已存在时改名或覆盖", async ({ openScenario }) => {
  const page = await openScenario("srv-dump-exists");
  await page.getByRole("button", { name: /^导出仓库 / }).first().click();
  const box = page.getByRole("dialog");
  await box.getByLabel("保存到", { exact: true }).fill("/tmp/a.dump");
  await box.getByRole("button", { name: "开始导出" }).click();
  await expect(box).toContainText("目标位置已经有同名文件");
  await expect(box.getByRole("button", { name: "覆盖并导出" })).toBeInViewport();
  await box.getByRole("button", { name: "改名并继续" }).click();
  await expect(box).toContainText("仓库导出完成");
  await expect(box).toContainText("/tmp/a-2.dump");
});

test("UI-89 导出：离开弹窗后状态舱还在并能取消，不算失败", async ({ openScenario }) => {
  const page = await openScenario("srv-dump-slow");
  await page.getByRole("button", { name: /^导出仓库 / }).first().click();
  const box = page.getByRole("dialog");
  await box.getByRole("button", { name: "开始导出" }).click();
  await expect(box).toContainText(/r\d+ \/ r\d+，已写入/);
  await expect(page.locator(".pod").getByText("正在导出")).toHaveCount(0);
  await box.getByRole("button", { name: "放到后台继续" }).click();
  const pod = page.locator(".pod");
  await expect(pod).toContainText("正在导出");
  await page.getByRole("button", { name: "账号与权限" }).click();
  await expect(pod).toContainText("正在导出");
  await pod.getByRole("button", { name: "查看" }).click();
  await expect(page.getByRole("dialog")).toContainText("放到后台继续");
  await page.getByRole("dialog").getByRole("button", { name: "放到后台继续" }).click();
  await pod.getByRole("button", { name: "取消" }).click();
  await expect(pod).toContainText("已取消导出");
  await expect(page.getByText("没有完成")).toHaveCount(0);
});

test("UI-90 导入：三种文件问题拦住开始按钮，原因在底栏", async ({ openScenario }) => {
  const page = await openScenario("srv-dump");
  await page.getByRole("button", { name: "从文件导入…" }).click();
  const box = dialog(page, "从文件导入新仓库");
  const path = box.getByLabel("导出文件路径");
  for (const [file, why] of [["/data/notes.txt", "这不是 SVN 导出文件"], ["/data/a.dump.gz", "这是压缩文件"], ["/data/incr.dump", "这是增量导出文件"]]) {
    await path.fill(file);
    await path.press("Enter");
    await expect(box.locator("[data-problem]")).toContainText(why);
    await expect(box.locator(".ds-why")).toContainText(why);
    await expect(box.getByRole("button", { name: "开始导入" })).toBeDisabled();
  }
  await path.fill("/data/missing.dump");
  await path.press("Enter");
  await expect(box).toContainText("No such file");
});

test("UI-91 导入：属性不规范时勾选跳过后重试，完成后出现新仓库", async ({ openScenario }) => {
  const page = await openScenario("srv-dump-local-prop");
  await page.getByRole("button", { name: "从文件导入…" }).click();
  const box = dialog(page, "从文件导入新仓库");
  await box.getByRole("button", { name: "选择文件…" }).click();
  await expect(box).toContainText("已识别 SVN 导出文件");
  await box.getByLabel("新仓库名称").fill("team-docs");
  await expect(box).toContainText("已经有叫 team-docs 的仓库");
  await box.getByLabel("新仓库名称").fill("payment-core");
  await box.getByRole("button", { name: "开始导入" }).click();
  await expect(box).toContainText("属性格式不规范");
  const again = box.getByRole("button", { name: "跳过检查并重新导入" });
  await expect(again).toBeDisabled();
  await box.getByLabel(/跳过历史属性格式检查/).check();
  await again.click();
  await expect(box).toContainText("已导入新仓库 payment-core");
  await box.getByRole("button", { name: "打开新仓库" }).click();
  await expect(page.locator(".bar h1")).toHaveText("payment-core");
});

test("UI-92 导入服务器上的文件：不定长进度，状态舱可取消", async ({ openScenario }) => {
  const page = await openScenario("srv-dump-slow");
  await page.getByRole("button", { name: "从文件导入…" }).click();
  const box = dialog(page, "从文件导入新仓库");
  await box.getByLabel("导出文件路径").fill("/data/all.dump");
  await box.getByLabel("导出文件路径").press("Enter");
  await box.getByLabel("新仓库名称").fill("payment-core");
  await box.getByRole("button", { name: "开始导入" }).click();
  await expect(box.locator(".prog-track.ind")).toBeVisible();
  await expect(box).toContainText(/当前版本 r\d+/);
  await box.getByRole("button", { name: "放到后台继续" }).click();
  const pod = page.locator(".pod");
  await expect(pod).toContainText("正在导入 payment-core");
  await pod.getByRole("button", { name: "取消" }).click();
  await expect(pod).toContainText("已取消导入 payment-core");
});
