import { test, expect } from "./fixtures";
import { expectNoTruncation } from "./truncation";

type Page = import("@playwright/test").Page;
const sizes = [
  { width: 1280, height: 800 },
  { width: 960, height: 600 },
];
async function fits(page: Page, root: string) {
  await expect(page.locator(root).first()).toBeVisible();
  for (const size of sizes) {
    await page.setViewportSize(size);
    await expectNoTruncation(page, root);
  }
}

test("UI-230 英文分支菜单和合并面板", async ({ openScenario }) => {
  const page = await openScenario("br-menu", { lang: "en" });
  await expect(page.getByPlaceholder("Search branches and tags")).toBeVisible();
  await expect(page.getByRole("menuitem", { name: /New branch or tag/ })).toBeVisible();
  await page.getByRole("menuitem", { name: /Merge into trunk/ }).click();
  await expect(page.locator(".mgs")).toContainText("Revisions to merge");
  await fits(page, ".mgs");
});

test("UI-231 英文新建分支弹窗：标签和表单名称", async ({ openScenario }) => {
  const page = await openScenario("nb-dialog", { lang: "en" });
  const dlg = page.locator(".nd-dlg");
  await expect(dlg).toContainText("Copy the code on the server as a new branch.");
  await fits(page, ".nd-dlg");
  await dlg.getByRole("button", { name: "Tag", exact: true }).click();
  await expect(dlg).toContainText("Copy the code on the server as a new tag");
});

test("UI-232 英文冲突处理：文字冲突", async ({ openScenario }) => {
  const page = await openScenario("conflict-text", { lang: "en" });
  await expect(page.getByRole("button", { name: "Use mine", exact: true }).first()).toBeVisible();
  await expect(page.getByRole("button", { name: /Whole file/ })).toBeVisible();
  await fits(page, ".ck");
});

test("UI-233 英文时光机和贮藏弹窗", async ({ openScenario }) => {
  const page = await openScenario("st-dialog", { lang: "en" });
  await expect(page.locator(".dlg-st")).toContainText("Include unversioned files");
  await fits(page, ".dlg-root");
});

test("UI-234 英文时光机抽屉", async ({ openScenario }) => {
  const page = await openScenario("tm-list", { lang: "en" });
  await expect(page.locator(".tm-drawer")).toContainText("Kept for");
  await fits(page, ".tm-drawer");
});

test("UI-235 英文提交前检查和确认", async ({ openScenario }) => {
  const page = await openScenario("precommit-review", { lang: "en" });
  await expect(page.locator(".pk-dlg")).toContainText("Pre-commit check found");
  await fits(page, ".pk-dlg");
});

test("UI-236 英文更新前检查清单：句子之间有空格", async ({ openScenario }) => {
  const page = await openScenario("upf-sheet", { lang: "en" });
  const dlg = page.locator(".pk-dlg");
  await expect(dlg).toContainText("files changed on both sides");
  await expect(dlg).toContainText("before updating. Expect");
  await fits(page, ".pk-dlg");
});

test("UI-237 英文传输面板", async ({ openScenario }) => {
  const page = await openScenario("xf-u-done", { lang: "en" });
  await expect(page.getByRole("button", { name: "Undo this update" })).toBeVisible();
  await fits(page, ".xf-panel");
});

test("UI-238 中文不带出上下文后缀", async ({ openScenario }) => {
  const page = await openScenario("conflict-text");
  await expect(page.locator(".cf-prog-w")).toContainText("已选");
  await expect(page.locator("body")).not.toContainText("##");
});
