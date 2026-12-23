import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";

/** Every request made to a remote node so far (counted where the page calls the backend). */
const asked = (page: Page) => page.evaluate(() => (window as unknown as { __sshCalls?: string[] }).__sshCalls ?? []);
const card = (page: Page, name: string) => page.locator(".wc", { has: page.locator(".wc-n", { hasText: name }) });
const enterServer = (page: Page) => page.getByRole("tab", { name: "服务端" }).click();

test("UI-276 进「服务端」不连远程节点；点哪个连哪个", async ({ openScenario }) => {
  const page = await openScenario("srv-nodes");
  await enterServer(page);
  await expect(card(page, "这台电脑").locator(".nd-st")).toHaveText("运行中");
  for (const name of ["运营内网", "备份机房"]) await expect(card(page, name).locator(".nd-st")).toHaveText("未连接");
  await expect(card(page, "运营内网").locator(".wc-tile")).not.toHaveClass(/busy/);
  expect(await asked(page)).toEqual([]);

  await card(page, "运营内网").locator(".wc-row").click();
  await expect(card(page, "运营内网").locator(".nd-st")).toHaveText("已连接");
  await expect(card(page, "备份机房").locator(".nd-st")).toHaveText("未连接");
  const calls = await asked(page);
  expect(calls.length).toBeGreaterThan(0);
  expect(calls.filter((c) => !c.startsWith("ssh-3f8a21c4 "))).toEqual([]);

  // 切回本机：连过的节点保留状态，不再为状态去问它；离开「服务端」再回来还在原节点。
  await card(page, "这台电脑").locator(".wc-row").click();
  await expect(card(page, "这台电脑").locator(".nd-st")).toHaveText("运行中");
  const before = (await asked(page)).length;
  await expect(card(page, "运营内网").locator(".nd-st")).toHaveText("已连接");
  await page.getByRole("tab", { name: "工作副本" }).click();
  await enterServer(page);
  await expect(card(page, "这台电脑")).toHaveClass(/cur/);
  expect((await asked(page)).length).toBe(before);
});

test("UI-277 上次停在远程节点：这次第一次进「服务端」停在本机，不连远程", async ({ openScenario }) => {
  const page = await openScenario("srv-nodes");
  await page.evaluate(() => localStorage.setItem("opensvn.server.node", "ssh-3f8a21c4"));
  await page.reload();
  await page.waitForFunction(() => document.documentElement.dataset.mockReady === "1");
  await enterServer(page);
  await expect(card(page, "这台电脑")).toHaveClass(/cur/);
  await expect(card(page, "这台电脑").locator(".nd-st")).toHaveText("运行中");
  await expect(card(page, "运营内网").locator(".nd-st")).toHaveText("未连接");
  expect(await asked(page)).toEqual([]);
});
