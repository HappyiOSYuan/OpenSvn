import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";
import { expectNoTruncation } from "./truncation";

const cell = (page: Page, path: string, principal: string) => page.locator(`[data-cell="${path} ${principal}"]`);
async function setCell(page: Page, path: string, principal: string, label: string) {
  await cell(page, path, principal).click();
  await page.locator(".menu-pop").getByRole("menuitem", { name: new RegExp(`^${label}`) }).click();
}
async function rawText(page: Page) {
  await page.getByRole("button", { name: "原文", exact: true }).click();
  return page.getByRole("textbox", { name: "authz 原文" }).inputValue();
}

test("UI-26 权限默认只写进当前仓库的段，全局段不动", async ({ openScenario }) => {
  const page = await openScenario("srv-acl");
  await expect(page.getByText(/账号、密码和组由这 3 个仓库共用：team-docs/)).toBeVisible();
  await expect(page.getByText("改动会影响全部")).toHaveCount(0);
  await expect(cell(page, "/trunk", "@dev")).toHaveAccessibleName(/来自所有仓库/);
  await setCell(page, "/trunk", "@dev", "只读");
  await expect(cell(page, "/trunk", "@dev")).not.toHaveAccessibleName(/来自所有仓库/);
  const text = await rawText(page);
  expect(text).toContain("[team-docs:/trunk]\n@dev = r");
  expect(text).toContain("[/trunk]\n@dev = rw");
});

test("UI-27 「所有仓库」范围写进全局段，并写明影响哪些仓库", async ({ openScenario }) => {
  const page = await openScenario("srv-acl");
  await page.getByRole("button", { name: "所有仓库", exact: true }).click();
  await expect(page.getByText(/对 3 个仓库生效：team-docs/)).toBeVisible();
  await setCell(page, "/trunk", "@dev", "只读");
  await page.getByRole("button", { name: "检查并保存" }).click();
  const review = page.getByRole("dialog", { name: "保存权限" });
  await expect(review.locator(".eff-r").filter({ hasText: "/trunk" }).getByText("所有仓库")).toBeVisible();
  await page.keyboard.press("Escape");
  const text = await rawText(page);
  expect(text).toContain("[/trunk]\n@dev = r");
  expect(text).not.toContain("[team-docs:/trunk]");
});

test("UI-28 全局行改成只对此仓库生效", async ({ openScenario }) => {
  const page = await openScenario("srv-acl");
  await page.getByRole("button", { name: "/trunk 的更多操作" }).click();
  await page.locator(".menu-pop").getByRole("menuitem", { name: /改成只对 team-docs 生效/ }).click();
  await expect(cell(page, "/trunk", "@dev")).not.toHaveAccessibleName(/来自所有仓库/);
  const text = await rawText(page);
  expect(text).toContain("[team-docs:/trunk]\n@dev = rw");
  expect(text).not.toContain("\n[/trunk]");
});

test("UI-29 给个人单独设权限：出现可编辑的列", async ({ openScenario }) => {
  const page = await openScenario("srv-acl");
  await page.getByRole("button", { name: /lin\.zy/ }).first().click();
  await page.getByRole("button", { name: "单独给 TA 设权限" }).click();
  await expect(page.locator('th[data-col="lin.zy"]')).toBeVisible();
  await setCell(page, "/branches", "lin.zy", "无权限");
  await expect(cell(page, "/branches", "lin.zy")).toHaveAccessibleName(/无权限/);
  expect(await rawText(page)).toContain("[team-docs:/branches]\nlin.zy =");
});

test("UI-30 没有读取权限时不弹登录框，可以主动换账号", async ({ openScenario }) => {
  const page = await openScenario("rb-err-denied");
  await expect(page.getByText("没有权限读这个目录")).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.getByRole("button", { name: "换个账号登录" }).click();
  await expect(page.getByRole("dialog", { name: "需要登录" })).toBeVisible();
});

test("UI-31 远程节点主机框填仓库地址：说明原因，并能跳到添加仓库", async ({ openScenario }) => {
  const page = await openScenario("srv-node-add");
  const form = page.getByRole("dialog", { name: "添加远程节点" });
  await form.locator("#nf-name").fill("内网");
  await form.locator("#nf-user").fill("ops");
  await form.locator("#nf-key").fill("~/.ssh/id_ed25519");
  await form.locator("#nf-host").fill("svn://10.20.8.14/ops-console");
  await expect(form.getByText(/要填服务器的 SSH 主机/)).toBeVisible();
  await expect(form.getByRole("button", { name: "连接", exact: true })).toBeDisabled();
  await form.getByRole("button", { name: "去添加仓库" }).click();
  await expect(page.getByRole("dialog", { name: "添加仓库" }).locator("#bm-url")).toHaveValue("svn://10.20.8.14/ops-console");
});

test("UI-32 远程节点：端口留空可连接，user@host:port 自动拆开，IPv6 不拆", async ({ openScenario }) => {
  const page = await openScenario("srv-node-add");
  const form = page.getByRole("dialog", { name: "添加远程节点" });
  const host = form.locator("#nf-host");
  const port = form.locator("#nf-port");
  await form.locator("#nf-name").fill("内网");
  await form.locator("#nf-key").fill("~/.ssh/id_ed25519");
  await host.fill("fe80::1a2b:3c4d");
  await host.press("Tab");
  await expect(host).toHaveValue("fe80::1a2b:3c4d");
  await expect(port).toHaveValue("");
  await host.fill("ssh://ops@10.20.8.14:2222");
  await host.press("Tab");
  await expect(host).toHaveValue("10.20.8.14");
  await expect(port).toHaveValue("2222");
  await expect(form.locator("#nf-user")).toHaveValue("ops");
  await port.fill("");
  await expect(port).toHaveAttribute("placeholder", "22");
  await form.getByRole("button", { name: "连接", exact: true }).click();
  await expect(page.getByRole("dialog", { name: /内网/ }).getByText("连接 10.20.8.14:22")).toBeVisible();
});

const pathCells = (page: Page) => page.locator(".mx tbody td:first-child .path");
const titles = (page: Page) => pathCells(page).evaluateAll((els) => els.map((e) => e.getAttribute("title")));
const openRepo = async (page: Page, name: string) => {
  await page.evaluate((repo) => (window.location.hash = window.location.hash.replace(/repo\/[^/?]+/, `repo/${repo}`)), name);
  await expect(page.getByRole("button", { name: `仅 ${name}` })).toBeVisible();
};
const HERE = ["/", "/appleTree", "/appleTree/README.md", "/appleTree/tags/1.0", "/branches", "/importTree/trunk", "/tags", "/trunk"];
const SHARED = ["/appleTree", "/appleTree/README.md", "/appleTree/tags/1.0", "/importTree/trunk"];

test("UI-265 仓库里没有的共用路径默认收起，展开后标出；换回有目录的仓库照常列出", async ({ openScenario }) => {
  const page = await openScenario("srv-acl-paths");
  await expect.poll(() => titles(page)).toEqual(HERE);
  await expect(page.locator(".acl-folded")).toHaveCount(0);
  await openRepo(page, "settle-sandbox");
  await expect.poll(() => titles(page)).toEqual(["/", "/branches", "/release", "/tags", "/trunk"]);
  const gone = page.locator(".mx .acl-name", { hasText: "仓库里没有" });
  await expect(gone).toHaveCount(1); // 本仓库自己写的 /release
  const more = page.getByRole("button", { name: "另有 4 个所有仓库共用的路径，settle-sandbox 里没有" });
  await expect(more).toHaveAttribute("aria-expanded", "false");
  await more.click();
  await expect(more).toHaveAttribute("aria-expanded", "true");
  await expect.poll(() => titles(page)).toEqual(["/", "/branches", "/release", "/tags", "/trunk", ...SHARED]);
  await expect(gone).toHaveCount(5);
  await more.click();
  await expect(pathCells(page)).toHaveCount(5);
  await page.getByRole("button", { name: "所有仓库", exact: true }).click();
  await expect.poll(() => titles(page)).toEqual(HERE.filter((p) => p !== "/release"));
  await expect(gone).toHaveCount(0);
  await openRepo(page, "team-docs");
  await expect.poll(() => titles(page)).toEqual(HERE);
  await expect(gone).toHaveCount(0);
});

test("UI-266 路径写出相对上级的完整部分，带点的目录不画成文件", async ({ openScenario }) => {
  const page = await openScenario("srv-acl-paths");
  const at = (p: string) => page.locator(`.mx .path[title="${p}"]`);
  const indent = (p: string) => at(p).evaluate((el) => (el.parentElement as HTMLElement).style.paddingLeft);
  await expect(at("/appleTree/tags/1.0")).toHaveText("/tags/1.0");
  expect(await indent("/appleTree/tags/1.0")).toBe("16px");
  await expect(at("/importTree/trunk")).toHaveText("/importTree/trunk");
  expect(await indent("/importTree/trunk")).toBe("0px");
  await expect(at("/appleTree/tags/1.0").locator("svg.lucide-folder")).toHaveCount(1);
  await expect(at("/appleTree/README.md").locator("svg.lucide-file")).toHaveCount(1);
});

test("UI-267 读不到仓库里的路径时一行都不收起", async ({ openScenario }) => {
  const page = await openScenario("srv-acl-paths-fail");
  await expect.poll(() => titles(page)).toEqual(HERE);
  await openRepo(page, "settle-sandbox");
  await expect.poll(() => titles(page)).toEqual(["/", "/appleTree", "/appleTree/README.md", "/appleTree/tags/1.0", "/branches", "/importTree/trunk", "/release", "/tags", "/trunk"]);
  await expect(page.locator(".acl-folded")).toHaveCount(0);
  await expect(page.getByText("仓库里没有", { exact: true })).toHaveCount(0);
});

test("UI-268 英文权限表展开收起的路径，两个尺寸都不截断", async ({ openScenario }) => {
  const page = await openScenario("srv-acl-paths", { lang: "en" });
  await expect(pathCells(page)).toHaveCount(HERE.length);
  await page.evaluate(() => (window.location.hash = window.location.hash.replace("team-docs", "settle-sandbox")));
  await page.getByRole("button", { name: "4 more shared paths not in settle-sandbox" }).click();
  for (const [width, height] of [[1280, 800], [960, 600]] as const) {
    await page.setViewportSize({ width, height });
    await expectNoTruncation(page, ".paper.acl");
  }
});
