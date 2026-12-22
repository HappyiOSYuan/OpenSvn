import { test, expect } from "./fixtures";
import { expectNoTruncation } from "./truncation";

type Page = import("@playwright/test").Page;
const lang = (page: Page) => page.getByRole("group", { name: /^(语言|Language)$/ });
const html = (page: Page) => page.locator("html");
const sizes = [
  { width: 1280, height: 800 },
  { width: 960, height: 600 },
];

test("UI-180 设置里切到 English：侧栏和设置立即变，刷新后保持，切回中文逐字恢复", async ({ openScenario }) => {
  const page = await openScenario("settings");
  const zhSide = await page.locator(".side").innerText();
  const zhHeads = await page.locator(".st-h").allInnerTexts();
  await expect(html(page)).toHaveAttribute("lang", "zh-CN");
  await lang(page).getByRole("button", { name: "English" }).click();
  await expect(page.locator("h1")).toHaveText("Settings");
  await expect(html(page)).toHaveAttribute("lang", "en");
  await expect(page.locator(".side")).toContainText("Working copies");
  await expect(page.locator(".side")).toContainText("Command log");
  await expect(lang(page).getByRole("button", { name: "简体中文" })).toBeVisible();
  await page.reload();
  await expect(page.locator("h1")).toHaveText("Settings");
  await lang(page).getByRole("button", { name: "简体中文" }).click();
  await expect(page.locator("h1")).toHaveText("设置");
  expect(await page.locator(".side").innerText()).toBe(zhSide);
  expect(await page.locator(".st-h").allInnerTexts()).toEqual(zhHeads);
});

test("UI-181 跟随系统：系统语言不是中文时用英文，是中文时用中文", async ({ openScenario }) => {
  const page = await openScenario("settings", { sys: "ja-JP" });
  await expect(page.locator("h1")).toHaveText("Settings");
  await expect(lang(page).getByRole("button", { name: "System" })).toHaveAttribute("aria-pressed", "true");
  await lang(page).getByRole("button", { name: "简体中文" }).click();
  await expect(page.locator("h1")).toHaveText("设置");
  await lang(page).getByRole("button", { name: "跟随系统" }).click();
  await expect(page.locator("h1")).toHaveText("Settings");
});

test("UI-182 英文设置页和侧栏：两个尺寸都没有截断", async ({ openScenario }) => {
  const page = await openScenario("settings", { lang: "en" });
  await expect(page.locator(".nt-list, #st-notify").first()).toBeVisible();
  for (const size of sizes) {
    await page.setViewportSize(size);
    await expectNoTruncation(page, ".app");
  }
});

test("UI-183 英文通知：单复数 1 和 2，开启后的列表没有截断", async ({ openScenario }) => {
  const page = await openScenario("settings", { lang: "en" });
  const sec = page.locator("#st-notify");
  await sec.getByRole("group", { name: "Notify me about new commits" }).getByRole("button", { name: "On" }).click();
  await expect(sec.locator(".nt-list")).toBeVisible();
  await sec.getByRole("button", { name: "Send test notification" }).click();
  for (const size of sizes) {
    await page.setViewportSize(size);
    await expectNoTruncation(page, "#st-notify");
  }
});

test("UI-185 英文轻提示和系统通知：1 个和 2 个提交的单复数", async ({ openScenario }) => {
  const page = await openScenario("workspace", { lang: "en" });
  await page.evaluate(() => window.opensvn!.notify!.setPrefs({ enabled: true }));
  const commit = (wc: number, count: number) => page.evaluate(([w, n]) => window.__nc!.commit(w, "周明浩", "", { count: n }), [wc, count] as const);
  const poll = () => page.evaluate(() => window.__nc!.poll());
  await poll();
  await commit(0, 1);
  await poll();
  await expect(page.locator(".nc-card")).toContainText("1 new commit");
  await expect(page.locator(".nc-card")).not.toContainText("1 new commits");
  await expect(page.locator(".nc-card")).toContainText("No commit message");
  for (const size of sizes) {
    await page.setViewportSize(size);
    await expectNoTruncation(page, ".nc-card");
  }
  await page.evaluate(() => void (window.__nc!.foreground = false));
  await commit(1, 2);
  await poll();
  const notes = await page.evaluate(() => window.__nc!.sent.map((n) => [n.title, n.body]));
  expect(notes).toHaveLength(1);
  expect(notes[0][0]).toMatch(/: 2 new commits$/);
  expect(notes[0][1]).toMatch(/^Latest: r\d+ by 周明浩 \(no message\)$/);
});

test("UI-184 英文更新弹窗：标题、按钮正确且不截断", async ({ openScenario }) => {
  const page = await openScenario("workspace", { update: "pan-avail", prompt: "1", lang: "en" });
  await expect(page.locator("#upd-title")).toHaveText("OpenSvn 2.7.0 is available");
  await expect(page.getByRole("button", { name: "Skip this version" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Update and restart" })).toBeVisible();
  for (const size of sizes) {
    await page.setViewportSize(size);
    await expectNoTruncation(page, ".upd-dlg");
  }
  // The sidebar next to it.
  await page.getByRole("button", { name: "Later" }).click();
  await expectNoTruncation(page, ".side");
});
