import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";
import { expectNoTruncation } from "./truncation";

const row = (page: Page, name: string) => page.locator(`.hk-reg [data-hook="${name}"]`);
const head = (page: Page) => page.locator(".hk-ph");
const apply = (page: Page) => head(page).getByRole("button", { name: "应用改动", exact: true });
const applied = (page: Page) => head(page).getByRole("button", { name: "已应用", exact: true });
const dirRow = (page: Page, id: string) => page.locator(`[data-dir="${id}"]`);
const sw = (page: Page, name: string) => page.getByRole("switch", { name, exact: true });

/** One change in each of the nine forms, and the way back. */
const CHANGES: [string, (page: Page) => Promise<void>, (page: Page) => Promise<void>][] = (() => {
  const text = (label: string) => {
    let old = "";
    return [
      async (page: Page) => {
        const box = page.getByRole("textbox", { name: label });
        old = await box.inputValue();
        await box.fill(`${old}。`);
      },
      async (page: Page) => page.getByRole("textbox", { name: label }).fill(old),
    ] as const;
  };
  const flip = (label: string) => async (page: Page) => sw(page, label).click();
  return [
    ["start-commit", ...text("准备提交前的拒绝文字")],
    ["pre-commit", async (p) => dirRow(p, "r1").getByRole("switch").click(), async (p) => dirRow(p, "r1").getByRole("switch").click()],
    ["pre-revprop-change", ...text("修改历史属性前的拒绝文字")],
    ["pre-lock", flip("禁止强行抢走别人的锁"), flip("禁止强行抢走别人的锁")],
    ["pre-unlock", flip("限制强行解开别人的锁"), flip("限制强行解开别人的锁")],
    ["post-commit", flip("提交成功后显示自定义信息"), flip("提交成功后显示自定义信息")],
    ["post-revprop-change", flip("开启历史修改记录"), flip("开启历史修改记录")],
    ["post-lock", flip("开启锁定日志记录"), flip("开启锁定日志记录")],
    ["post-unlock", flip("开启解锁日志记录"), flip("开启解锁日志记录")],
  ];
})();

test("UI-291 九个钩子：改一项是「未保存」，改回去是「已应用」，应用后保持", async ({ openScenario }) => {
  test.setTimeout(90_000);
  const page = await openScenario("srv-hooks-full");
  for (const [hook, change, undo] of CHANGES) {
    await row(page, hook).click();
    // post-revprop-change is not created and post-unlock is off in this repository: switch them on first.
    if (hook === "post-revprop-change") {
      await row(page, hook).getByRole("switch").click();
      await apply(page).click();
    }
    if (hook === "post-unlock") await page.getByRole("button", { name: "重新启用" }).click();
    await expect(applied(page), hook).toBeDisabled();
    await change(page);
    await expect(apply(page), hook).toBeEnabled();
    await expect(head(page), hook).toContainText("未保存");
    await undo(page);
    await expect(applied(page), hook).toBeDisabled();
    await change(page);
    await apply(page).click();
    await expect(applied(page), hook).toBeDisabled();
    await expect(head(page), hook).not.toContainText("未保存");
  }
});

test("UI-292 目录规则：新增、校验、改、停用、搜索、删除，应用后还在", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-full");
  await row(page, "pre-commit").click();
  await page.getByRole("button", { name: "新增目录规则" }).click();
  await expect(apply(page)).toBeDisabled();
  await expect(apply(page)).toHaveAttribute("title", "有目录规则还没有名称");
  await page.getByPlaceholder("例如：发布分支非工作时间保护").fill("文档目录只限运营");
  await page.getByRole("textbox", { name: "受保护目录" }).fill("/trunk/docs");
  await page.getByRole("button", { name: /返回目录规则列表（共 4 条）/ }).click();
  await apply(page).click();
  await expect(applied(page)).toBeDisabled();

  const search = page.getByRole("textbox", { name: "搜索目录规则" });
  await search.fill("/trunk/docs");
  await expect(page.locator("[data-dir]")).toHaveCount(1);
  await page.getByRole("button", { name: "编辑 文档目录只限运营" }).click();
  await page.getByRole("textbox", { name: "目录规则的拒绝文字" }).fill("文档目录下班后不能改。");
  await page.getByRole("button", { name: /返回目录规则列表/ }).click();
  await sw(page, "启停 文档目录只限运营").click();
  await expect(page.locator("[data-dir]")).toContainText("已停用");
  await search.fill("没有这种规则");
  await expect(page.getByText("没有匹配「没有这种规则」的目录规则")).toBeVisible();
  await page.locator(".hk-pick-empty").getByRole("button", { name: "清空搜索" }).click();
  await expect(page.locator("[data-dir]")).toHaveCount(4);
  await page.getByRole("button", { name: "删除 文档目录只限运营" }).click();
  await expect(page.locator("[data-dir]")).toHaveCount(3);
  await apply(page).click();
  await expect(applied(page)).toBeDisabled();
  await row(page, "pre-lock").click();
  await row(page, "pre-commit").click();
  await expect(page.locator("[data-dir]")).toHaveCount(3);
});

test("UI-293 选人：200 个账号 30 个组，搜索、多选、查不到、清空", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-full");
  await row(page, "start-commit").click();
  await page.getByRole("button", { name: "选择人员与组" }).click();
  const dlg = page.getByRole("dialog", { name: "选择允许提交的人员与组" });
  await expect(dlg.getByText("全部 230")).toBeVisible();
  const search = dlg.getByRole("textbox");
  await search.fill("zhang.w");
  await dlg.getByRole("option", { name: /zhang\.wei/ }).click();
  await search.fill("@qa");
  await dlg.getByRole("option", { name: /@qa/ }).click();
  await expect(dlg.getByText("已选 4 项")).toBeVisible();
  await search.fill("查无此人");
  await expect(dlg.getByText("没有找到匹配「查无此人」的账号或组")).toBeVisible();
  await dlg.getByRole("button", { name: "清空搜索条件" }).click();
  await dlg.getByRole("button", { name: "完成" }).click();
  await expect(page.locator(".hk-people").first()).toContainText("zhang.wei");
  await expect(apply(page)).toBeEnabled();
  await page.getByRole("button", { name: "移除 zhang.wei" }).click();
  await page.getByRole("button", { name: "移除 @qa" }).click();
  await expect(applied(page)).toBeDisabled();
});

test("UI-294 新仓库没有账号：总览和规则编辑都指到用户与权限", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-new");
  await expect(page.getByText("这是一个新仓库，还没有创建仓库账号")).toBeVisible();
  await page.locator('[data-starter="dir"]').click();
  await expect(page.getByText("这个仓库还没有账号")).toBeVisible();
  await expect(head(page)).toContainText("未保存");
  await page.getByRole("button", { name: "去创建账号" }).click();
  // Leaving the page with the draft asks first.
  const ask = page.getByRole("dialog", { name: "提交写入前有未保存的改动" });
  await ask.getByRole("button", { name: "不保存并切换" }).click();
  await expect(page.getByRole("button", { name: "用户与权限" })).toHaveAttribute("aria-pressed", "true");
});

test("UI-295 非工作时段模板、跨午夜和一周示意", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-full");
  await row(page, "pre-commit").click();
  await page.getByRole("button", { name: "新增目录规则" }).click();
  await page.getByRole("button", { name: "填入非工作时段模板" }).click();
  const starts = page.getByRole("textbox", { name: "开始时间" });
  const ends = page.getByRole("textbox", { name: "结束时间" });
  await expect(starts).toHaveCount(3);
  expect(await starts.evaluateAll((list) => list.map((e) => (e as HTMLInputElement).value))).toEqual(["00:00", "18:00", "00:00"]);
  expect(await ends.evaluateAll((list) => list.map((e) => (e as HTMLInputElement).value))).toEqual(["09:00", "24:00", "24:00"]);
  const bars = (day: number) => page.locator(`[data-day="${day}"] .hk-track > span`);
  await expect(bars(1)).toHaveCount(2);
  await expect(bars(6)).toHaveCount(1);
  // Monday to Friday 18:00 to 09:00 the next day reaches into Saturday morning.
  await page.getByRole("button", { name: "删除时段" }).nth(2).click();
  await page.getByRole("button", { name: "删除时段" }).nth(0).click();
  await ends.first().fill("09:00");
  await ends.first().press("Tab");
  await expect(page.getByText("跨午夜至次日 09:00")).toBeVisible();
  await expect(bars(6)).toHaveCount(1);
  await expect(bars(7)).toHaveCount(0);
  await ends.first().fill("18:00");
  await ends.first().press("Tab");
  await expect(page.getByText("开始和结束时间不能一样").first()).toBeVisible();
  await page.getByRole("button", { name: /返回目录规则列表/ }).click();
  await row(page, "pre-lock").click();
  await page.getByRole("dialog").getByRole("button", { name: "不保存并切换" }).click();
  await expect(head(page)).toContainText("锁定文件前");
});

test("UI-296 总览：说清谁在什么时候被拦，点一行直达", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-full");
  const rules = page.locator('[data-block="rules"]');
  await expect(rules).toContainText("仅允许 @release");
  await expect(rules).toContainText("周一至周五 00:00 至 09:00、18:00 至 24:00");
  await expect(head(page)).toContainText("已开无规则 1");
  await rules.getByRole("row", { name: /结算模块只限结算组/ }).getByRole("button", { name: "修改" }).click();
  await expect(page.getByPlaceholder("例如：发布分支非工作时间保护")).toHaveValue("结算模块只限结算组");
});

test("UI-297 空仓库总览：改历史说明本来就不允许，起步卡片进草稿", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-empty");
  await expect(head(page)).toContainText("9 个钩子均未启用");
  await expect(page.getByText("修改历史提交说明本来就不允许", { exact: false })).toBeVisible();
  await page.locator('[data-starter="lock"]').click();
  await expect(page.getByText("草稿模式，尚未写入服务器")).toBeVisible();
  await expect(row(page, "pre-lock")).toContainText("草稿未生效");
  await apply(page).click();
  await expect(applied(page)).toBeDisabled();
  await expect(row(page, "pre-lock").getByRole("switch")).toHaveAttribute("aria-checked", "true");
});

test("UI-298 脚本出错：总览给出修复入口，停用是次要操作", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-error");
  await expect(page.getByText("提交写入前（pre-commit）脚本第 14 行有错误")).toBeVisible();
  await expect(row(page, "pre-commit")).toContainText("脚本出错");
  await row(page, "pre-commit").click();
  await page.getByRole("button", { name: "查看脚本" }).first().click();
  await expect(page.getByRole("textbox", { name: "pre-commit.local 脚本内容" })).toBeVisible();
  await expect(page.getByText("语法预检未通过")).toBeVisible();
});

test("UI-299 手工改过的脚本：表单锁定，恢复为表单管理时先备份", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-manual");
  await row(page, "pre-lock").click();
  await expect(page.getByText("脚本被手工改过，当前无法按表单解析")).toBeVisible();
  await expect(sw(page, "禁止强行抢走别人的锁")).toBeDisabled();
  await page.getByRole("button", { name: "恢复为表单管理" }).click();
  await page.getByRole("dialog", { name: "恢复为表单管理？" }).getByRole("button", { name: "备份并恢复" }).click();
  await expect(sw(page, "禁止强行抢走别人的锁")).toBeEnabled();
  await expect(page.getByText("手改过的文件已先备份", { exact: false })).toBeVisible();
});

test("UI-300 应用失败：填的内容保留，重试成功；应用中有状态", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-applyfail");
  await row(page, "pre-lock").click();
  await sw(page, "禁止强行抢走别人的锁").click();
  await apply(page).click();
  await expect(page.getByText("应用改动失败")).toBeVisible();
  await expect(sw(page, "禁止强行抢走别人的锁")).toHaveAttribute("aria-checked", "false");
  await page.getByRole("button", { name: "重试应用" }).click();
  await expect(applied(page)).toBeDisabled();
  await expect(page.getByText("应用改动失败")).toHaveCount(0);
});

test("UI-301 有未保存的表单：切钩子、页签、仓库都先问；保存并切换会写入", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-full");
  await row(page, "pre-lock").click();
  await sw(page, "禁止强行抢走别人的锁").click();
  const ask = page.getByRole("dialog", { name: "锁定文件前有未保存的改动" });
  const stay = () => ask.getByRole("button", { name: "留在当前" }).click();
  await row(page, "pre-unlock").click();
  await expect(ask).toContainText("切换到「解锁文件前（pre-unlock）」");
  await stay();
  await page.getByRole("button", { name: "概况", exact: true }).click();
  await stay();
  await page.locator(".side-body").getByText("settle-sandbox").click();
  await stay();
  await row(page, "pre-unlock").click();
  await ask.getByRole("button", { name: "保存并切换", exact: true }).click();
  await expect(head(page)).toContainText("解锁文件前");
  await row(page, "pre-lock").click();
  await expect(sw(page, "禁止强行抢走别人的锁")).toHaveAttribute("aria-checked", "false");
  await expect(applied(page)).toBeDisabled();
});

test("UI-302 试一下：拦下、放行、无法预先判断、脚本出错", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-full");
  await head(page).getByRole("button", { name: "试一下" }).click();
  const verdict = page.locator("[data-verdict]");
  await page.locator('[data-scene="block"]').click();
  await expect(verdict).toHaveAttribute("data-verdict", "refuse");
  await expect(page.locator('[data-preview="try"]')).toContainText("svn: E165001: Commit blocked by start-commit hook");
  // Inside the list of names the built in checks and the own script still cannot be tried: never shown as a pass.
  await page.locator('[data-scene="pass"]').click();
  await expect(verdict).toHaveAttribute("data-verdict", "unknown");
  await expect(verdict).toContainText("无法预先判断");
  await page.getByRole("combobox", { name: "模拟操作" }).selectOption("revprop");
  await expect(verdict).toHaveCount(0);
  await page.getByRole("button", { name: "判断", exact: true }).click();
  await expect(verdict).toHaveAttribute("data-verdict", "pass");
  await page.getByRole("button", { name: "返回" }).click();
  await expect(head(page)).toContainText("总览");
});

test("UI-303 试一下：语法错误的脚本给「脚本出错」；有未应用改动时写明按已应用的判断", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-error");
  await row(page, "pre-lock").click();
  await sw(page, "禁止强行抢走别人的锁").click();
  await head(page).getByRole("button", { name: "试一下" }).click();
  await expect(page.getByText("按已应用的规则判断，未应用的改动不算在内。")).toBeVisible();
  await page.locator('[data-scene="error"]').click();
  await expect(page.locator("[data-verdict]")).toHaveAttribute("data-verdict", "error");
  await page.locator("[data-verdict]").getByRole("button", { name: "查看脚本" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "不保存并切换" }).click();
  await expect(page.getByRole("textbox", { name: "pre-commit.local 脚本内容" })).toBeVisible();
});

test("UI-304 群机器人地址默认遮住，测试失败只提示不泄露", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-full");
  await row(page, "post-commit").click();
  const url = page.getByRole("textbox", { name: "群机器人地址" });
  await expect(url).not.toHaveValue(/8f3a1c62/);
  await url.focus();
  await expect(url).toHaveValue(/key=8f3a1c62/);
  await url.fill("https://example.invalid/fail?key=secret-token-123456");
  await url.blur();
  await expect(url).not.toHaveValue(/secret-token/);
  await page.getByRole("button", { name: "测试推送" }).click();
  await expect(page.getByText("群机器人地址当前不通")).toBeVisible();
  expect(await page.locator("body").innerText()).not.toContain("secret-token");
  await url.fill("https://example.invalid/ok?key=abc");
  await expect(url).toHaveValue("https://example.invalid/ok?key=abc");
  await url.blur();
  await expect(page.getByText("群机器人地址当前不通")).toHaveCount(0);
  await page.getByRole("button", { name: "测试推送" }).click();
  await expect(page.getByText("测试消息已发送")).toBeVisible();
  await apply(page).click();
  await expect(applied(page)).toBeDisabled();
});

test("UI-305 查看记录：有记录和没有记录", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-full");
  await row(page, "post-lock").click();
  await page.getByRole("button", { name: "查看记录" }).click();
  const dlg = page.getByRole("dialog", { name: "锁定文件后的记录" });
  await expect(dlg.locator(".hk-log")).toContainText("/design/home.psd");
  await expect(dlg).toContainText("opensvn-logs/post-lock.log");
  await page.keyboard.press("Escape");
  await row(page, "post-revprop-change").click();
  await page.getByRole("button", { name: "查看记录" }).click();
  await expect(page.getByRole("dialog", { name: "修改历史属性后的记录" })).toBeVisible();
});

test("UI-306 原样示例一次换掉全部", async ({ openScenario }) => {
  const page = await openScenario("srv-hook-sample");
  await expect(head(page)).toContainText("示例脚本 6");
  const bar = page.locator(".hk-sample");
  await bar.getByRole("button", { name: "换成能用的脚本" }).click();
  await expect(bar).toHaveCount(0);
  await expect(head(page)).not.toContainText("示例脚本");
});

test("UI-307 键盘：选钩子、开关、单选组", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-full");
  await row(page, "pre-revprop-change").focus();
  await page.keyboard.press("Enter");
  await expect(head(page)).toContainText("修改历史属性前");
  const radios = page.getByRole("radio");
  await radios.nth(2).focus();
  await page.keyboard.press("ArrowUp");
  await expect(radios.nth(1)).toHaveAttribute("aria-checked", "true");
  await page.keyboard.press("ArrowDown");
  await expect(applied(page)).toBeDisabled();
  await row(page, "pre-lock").getByRole("switch").focus();
  await page.keyboard.press("Space");
  await expect(row(page, "pre-lock").getByRole("switch")).toHaveAttribute("aria-checked", "false");
  await page.keyboard.press("Space");
  await expect(row(page, "pre-lock").getByRole("switch")).toHaveAttribute("aria-checked", "true");
});

for (const [n, theme, lang] of [["308", "light", "zh"], ["309", "dark", "en"]] as const) {
  test(`UI-${n} 两个尺寸、${theme === "dark" ? "深色英文" : "浅色中文"}：各页不横向溢出、标签和按钮不截断`, async ({ openScenario }) => {
    test.setTimeout(90_000);
    const page = await openScenario("srv-hooks-full", { theme, ...(lang === "en" ? { lang } : {}) });
    if (theme === "dark") await expect(page.locator("html")).toHaveClass(/dark/);
    const check = async (where: string) => {
      for (const [width, height] of [[1280, 800], [960, 600]] as const) {
        await page.setViewportSize({ width, height });
        await expectNoTruncation(page, ".hk-pane");
        const wide = await page.evaluate(() =>
          [...document.querySelectorAll<HTMLElement>(".hk-pane .hk-body, .hk-pane .hk-flat, .hk-sim-form, .hk-sim-res, .hk-reg .hk-list")].filter((e) => e.scrollWidth > e.clientWidth + 1).map((e) => e.className),
        );
        expect(wide, `${where} ${width}`).toEqual([]);
      }
    };
    await check("overview");
    for (const [hook] of CHANGES) {
      await row(page, hook).click();
      await check(hook);
    }
    await row(page, "pre-commit").click();
    await page.locator("[data-dir] .hk-dr-a .btn:not(.icon)").first().click();
    await check("rule editor");
    await head(page).locator(".btn").first().click();
    await check("try");
  });
}

/** Empty the pre-lock settings of the full repository, set what the case needs, apply and open 试一下. */
async function tryLock(page: Page, zh: boolean, set: { folder?: string; type?: string }) {
  await row(page, "pre-lock").click();
  const remove = (name: string) => page.getByRole("button", { name: zh ? `移除 ${name}` : `Remove ${name}`, exact: true }).click();
  for (const name of ["@design", "/design", ".psd", ".sketch"]) await remove(name);
  await page.locator(".hk-pane .hk-switch-row").getByRole("switch").click();
  const add = async (list: string, value: string) => {
    const box = page.locator(`[data-list="${list}"]`);
    await box.locator("button.is-add").click();
    await box.locator("input").fill(value);
    await box.locator("input").press("Enter");
  };
  if (set.folder) await add("paths", set.folder);
  if (set.type) await add("extensions", set.type);
  await head(page).locator(".btn.pri").click();
  await expect(head(page).locator(".btn.pri")).toBeDisabled();
  await head(page).locator(".btn").first().click();
}

for (const [n, lang] of [["310", "zh"], ["311", "en"]] as const) {
  const zh = lang === "zh";
  test(`UI-${n} 试一下的锁定场景和结果一致（${zh ? "中文" : "英文"}）：只限目录、没有名单`, async ({ openScenario }) => {
    const page = await openScenario("srv-hooks-full", zh ? {} : { lang });
    await tryLock(page, zh, { folder: "/design" });
    await expect(page.locator('[data-scene="lock"]')).toHaveCount(0);
    await expect(page.locator('[data-scene="steal"]')).toHaveCount(0);
    const outside = page.locator('[data-scene="outside"]');
    await expect(outside).toHaveText(zh ? "锁定范围外的文件" : "Lock outside the scope");
    await outside.click();
    await expect(page.locator("[data-verdict]")).toHaveAttribute("data-verdict", "refuse");
  });
}

test("UI-312 范围外场景凑不出就不给：目录是 /；类型含 txt 时换别的文件", async ({ openScenario }) => {
  const page = await openScenario("srv-hooks-full");
  await tryLock(page, true, { folder: "/", type: "txt" });
  await page.locator('[data-scene="outside"]').click();
  await expect(page.locator("[data-verdict]")).toHaveAttribute("data-verdict", "refuse");
  await expect(page.locator(".hk-paths")).toHaveValue("/example.bin");
  await page.getByRole("button", { name: "返回" }).click();
  await row(page, "pre-lock").click();
  await page.getByRole("button", { name: "移除 .txt", exact: true }).click();
  await apply(page).click();
  await expect(applied(page)).toBeDisabled();
  await head(page).getByRole("button", { name: "试一下" }).click();
  await expect(page.locator('[data-scene="revprop"]')).toBeVisible();
  await expect(page.locator('[data-scene="outside"], [data-scene="lock"]')).toHaveCount(0);
});

for (const [n, lang] of [["313", "zh"], ["314", "en"]] as const) {
  test(`UI-${n} 有名单时（${lang === "zh" ? "中文" : "英文"}）：名单外、范围外、抢锁三个场景都被拦下`, async ({ openScenario }) => {
    const page = await openScenario("srv-hooks-full", lang === "zh" ? {} : { lang });
    await head(page).locator(".btn").first().click();
    for (const key of ["lock", "outside", "steal"]) {
      await page.locator(`[data-scene="${key}"]`).click();
      await expect(page.locator("[data-verdict]"), key).toHaveAttribute("data-verdict", "refuse");
    }
  });
}
