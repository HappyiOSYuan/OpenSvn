import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";

const URL = "https://svn.internal.example.com:8443/repos/secure-repo";
/** A click without `force` fails when something else covers the target. */
const HIT = { timeout: 5_000 };

async function addSecureRepo(openScenario: (name: string) => Promise<Page>) {
  const page = await openScenario("login-add");
  await page.getByRole("button", { name: "添加仓库书签" }).click();
  const add = page.getByRole("dialog", { name: "添加仓库" });
  await add.locator("#bm-url").fill(URL);
  await add.locator("#bm-name").fill("安全仓库");
  await add.getByRole("button", { name: "添加", exact: true }).click();
  const login = page.getByRole("dialog", { name: "需要登录" });
  await expect(login).toBeVisible();
  return { page, add, login };
}

test("UI-22 添加仓库时要求登录：登录框在最上层，登录后书签添加成功", async ({ openScenario }) => {
  const { page, add, login } = await addSecureRepo(openScenario);
  await login.locator("#auth-user").click(HIT);
  await login.locator("#auth-user").fill("linzhiyuan");
  await login.locator("#auth-pass").click(HIT);
  await page.keyboard.type("demo-password");
  await login.getByRole("button", { name: "登录", exact: true }).click(HIT);
  await expect(login).toHaveCount(0);
  await expect(add).toHaveCount(0);
  await expect(page.getByText("已添加书签 安全仓库")).toBeVisible();
});

test("UI-23 登录框上按 Esc：只关登录框，添加仓库里的内容还在", async ({ openScenario }) => {
  const { page, add, login } = await addSecureRepo(openScenario);
  await login.locator("#auth-pass").click(HIT);
  await page.keyboard.press("Escape");
  await expect(login).toHaveCount(0);
  await expect(add).toBeVisible();
  await expect(add.locator("#bm-url")).toHaveValue(URL);
  await expect(add.locator("#bm-name")).toHaveValue("安全仓库");
  await expect.poll(() => add.evaluate((el) => el.contains(document.activeElement))).toBe(true);
});

test("UI-24 服务端对话框上再开一个对话框：后开的在上面，Esc 只关它", async ({ openScenario }) => {
  const page = await openScenario("srv-protect");
  const lower = page.getByRole("dialog", { name: "保护分支" });
  await expect(lower).toBeVisible();
  // The login dialog is mounted before the server page's dialogs, so only the opening order can put it on top.
  await page.evaluate(() => {
    const app = (document.querySelector("#app") as unknown as { __vue_app__: { config: { globalProperties: { $pinia: { _s: Map<string, { requestAuth: (o: object) => void }> } } } } }).__vue_app__;
    app.config.globalProperties.$pinia._s.get("ui")!.requestAuth({ server: "svn://repo.internal", realm: "demo" });
  });
  const login = page.getByRole("dialog", { name: "需要登录" });
  await login.locator("#auth-pass").click(HIT);
  await page.keyboard.press("Escape");
  await expect(login).toHaveCount(0);
  await expect(lower).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(lower).toHaveCount(0);
});

test("UI-25 已打开的弹层（版本选择）要让登录框盖住它，关掉后恢复层级", async ({ openScenario }) => {
  const page = await openScenario("rb-rev-pop");
  const pop = page.locator(".rev-pop");
  await expect(pop).toBeVisible();
  await page.evaluate(() => {
    const app = (document.querySelector("#app") as unknown as { __vue_app__: { config: { globalProperties: { $pinia: { _s: Map<string, { requestAuth: (o: object) => void }> } } } } }).__vue_app__;
    app.config.globalProperties.$pinia._s.get("ui")!.requestAuth({ server: "svn://repo.internal", realm: "demo" });
  });
  await expect(page.getByRole("dialog", { name: "需要登录" })).toBeVisible();
  const covered = () =>
    pop.evaluate((el) => {
      const r = el.getBoundingClientRect();
      return !!document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)?.closest(".dlg-root");
    });
  expect(await covered()).toBe(true);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: "需要登录" })).toHaveCount(0);
  await expect(pop).toBeVisible();
  await expect.poll(covered).toBe(false);
});
