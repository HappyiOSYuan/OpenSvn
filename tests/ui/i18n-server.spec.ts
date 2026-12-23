// 英文界面下的服务端页面和访问相关弹窗：两个尺寸都没有截断，关键文案是英文。
// 演示场景里按中文文字点按钮的步骤在英文下不生效，所以这里自己点。
import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";
import { expectNoTruncation } from "./truncation";

const sizes = [
  { width: 1280, height: 800 },
  { width: 960, height: 600 },
];
const button = (page: Page, name: string | RegExp) => page.getByRole("button", { name, exact: typeof name === "string" }).first();

interface Screen {
  n: number;
  scenario: string;
  /** An English text of the server or access components that must be on the screen. */
  text: string | RegExp;
  /** Where to look for cut-off text; the dialog when one is open. */
  root?: string;
  open?: (page: Page) => Promise<unknown>;
}

const DIALOG = "[role=dialog]";
const SCREENS: Screen[] = [
  { n: 190, scenario: "srv-local", text: "Import from file…" },
  { n: 191, scenario: "srv-repo-info", text: "Access settings" },
  { n: 192, scenario: "srv-acl", text: "Protect branch…" },
  { n: 193, scenario: "srv-people", text: "Account and rule sources" },
  { n: 194, scenario: "srv-hook", text: "Require a commit message", open: (p: Page) => p.locator('.hk-reg [data-hook="pre-commit"]').click() },
  { n: 195, scenario: "srv-hook-install", text: "Install and self-test", root: DIALOG },
  { n: 196, scenario: "srv-bak", text: "Back up now" },
  { n: 197, scenario: "srv-remote", text: "Connection settings…" },
  { n: 198, scenario: "srv-node-add", text: "Add remote node", root: DIALOG },
  { n: 199, scenario: "srv-acl-review", text: "Checks before saving", root: ".eff-r, [role=dialog] .sv-sec" },
  { n: 200, scenario: "srv-user-add", text: "Create user", root: DIALOG },
  { n: 201, scenario: "srv-sched-partial", text: "Last backup: 2 repositories failed (6 succeeded)" },
  { n: 202, scenario: "srv-sched-none", text: "Scheduled backup install", root: DIALOG, open: async (p) => (await button(p, "The server").click(), await button(p, "Preview and install…").click()) },
  { n: 203, scenario: "srv-people", text: /Columns: User name/, root: DIALOG, open: (p) => button(p, /批量导入|Import users|Bulk import/).click() },
  { n: 204, scenario: "srv-acl", text: "Choose targets and method", root: DIALOG, open: (p) => button(p, "Copy to repos…").click() },
  { n: 205, scenario: "srv-local", text: "Export repository team-docs", root: DIALOG, open: (p) => button(p, "Export repository team-docs").click() },
  { n: 206, scenario: "ah-ssh-host", text: "Matches, trust host", root: "[role=dialog]:has(.ah-or)", open: async (p) => (await button(p, "Test connection").click(), await button(p, "See why and what to do").click()) },
  { n: 207, scenario: "ah-cc-add", text: "Add client certificate", root: DIALOG, open: (p) => button(p, "Add certificate").click() },
  { n: 208, scenario: "ah-is-dlg", text: "Set up issue rule", root: DIALOG, open: (p) => p.locator("#st-issue").getByRole("button", { name: "Set up" }).first().click() },
  { n: 209, scenario: "ah-up-card", text: "Upgrade working copy", root: ".ah-fmt" },
];

for (const s of SCREENS) {
  test(`UI-${s.n} 英文 ${s.scenario}：${s.text} 两个尺寸都没有截断`, async ({ openScenario }) => {
    const page = await openScenario(s.scenario, { lang: "en" });
    await s.open?.(page);
    await expect(page.getByText(s.text).first()).toBeVisible();
    for (const size of sizes) {
      await page.setViewportSize(size);
      // Segmented controls and grids settle one frame after a resize.
      await page.waitForTimeout(300);
      await expectNoTruncation(page, s.root ?? "body");
    }
  });
}
