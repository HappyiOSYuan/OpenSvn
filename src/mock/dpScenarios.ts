// Demo scenarios of the diff tools (npm run dev:mock, ?scenario=dp-...).
import type { Router } from "vue-router";
import { useConflictStore } from "../stores/conflict";
import { useDpStore } from "../stores/diffplus";
import { usePatchStore } from "../stores/patch";
import { usePodStore } from "../stores/pod";
import { useSettingsStore } from "../stores/settings";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";
import { useWsViewStore } from "../stores/wsView";
import * as cfd from "./conflictData";
import { F_CTRL, F_FEE, F_POM, F_RULE, F_YML, isDp } from "./dpData";

type S = { name: string; board: string; theme?: "light" | "dark"; size?: [number, number] };
const b = (name: string, board: string, extra: Partial<S> = {}): S[] => [
  { name, board },
  { name: `${name}-dark`, board: `${board}（深色）`, theme: "dark", ...extra },
  { name: `${name}-small`, board: `${board}（最小窗口）`, size: [960, 600], ...extra },
];
export const dpScenarios: S[] = [
  ...b("dp-opt-menu", "差异选项：弹层"),
  ...b("dp-ws-strip", "忽略空白：说明条"),
  ...b("dp-ws-only", "忽略空白：整个文件只有空白改动"),
  ...b("dp-ws-eol", "换行符：整个文件只是换行符变了"),
  { name: "dp-ws-eol-on", board: "忽略换行符：说明条" },
  ...b("dp-invisible", "显示不可见字符"),
  ...b("dp-hk-hover", "还原这一处：悬停"),
  { name: "dp-hk-kbd", board: "还原这一处：键盘" },
  { name: "dp-hk-off", board: "还原这一处：忽略空白时置灰" },
  { name: "dp-hk-done", board: "还原这一处：已还原，状态舱撤销" },
  { name: "dp-hk-last", board: "还原这一处：还原了最后一处" },
  { name: "dp-hk-stale", board: "还原这一处：文件又改过" },
  ...b("dp-sv-wc", "保存为补丁：本地改动"),
  { name: "dp-sv-secret", board: "保存为补丁：疑似密钥" },
  { name: "dp-sv-rev", board: "保存为补丁：一次提交" },
  { name: "dp-sv-cmp", board: "保存为补丁：一次比较" },
  { name: "dp-sv-done", board: "保存为补丁：已保存" },
  { name: "dp-pt-menu", board: "应用补丁：更多菜单" },
  { name: "dp-pt-load", board: "应用补丁：检查中" },
  ...b("dp-pt-ready", "应用补丁：预览（有打不上的）"),
  { name: "dp-pt-strip", board: "应用补丁：自动去层" },
  { name: "dp-pt-bad", board: "应用补丁：不是补丁文件" },
  { name: "dp-pt-rev", board: "应用补丁：反过来打" },
  ...b("dp-pt-done", "应用补丁：已应用，有一处没打上"),
  { name: "dp-pt-drop", board: "应用补丁：拖入遮罩" },
  ...b("dp-ex-set", "外部工具：设置"),
  { name: "dp-ex-set-custom", board: "外部工具：自定义命令" },
  { name: "dp-ex-set-err", board: "外部工具：自定义命令有误" },
  { name: "dp-ex-set-none", board: "外部工具：一个都没找到" },
  { name: "dp-ex-menu", board: "外部工具：设置里的下拉" },
  { name: "dp-ex-unset", board: "外部工具：还没选工具" },
  { name: "dp-ex-none", board: "外部工具：一个都没装" },
  { name: "dp-ex-open", board: "外部工具：已打开" },
  { name: "dp-ex-fail", board: "外部工具：打不开" },
  ...b("dp-cf-btn", "冲突页：外部工具入口"),
  ...b("dp-cf-wait", "冲突页：等外部工具关闭"),
  { name: "dp-cf-done", board: "冲突页：外部工具已关闭，冲突标记处理完" },
  { name: "dp-cf-left", board: "冲突页：还有冲突标记" },
  { name: "dp-cf-unset", board: "冲突页：还没选工具" },
];

interface H {
  waitFor: (c: () => unknown, ms?: number) => Promise<void>;
  sleep: (ms: number) => Promise<unknown>;
  path: string;
  name: string;
}

/** Returns true when the name was handled. */
export async function runDpScenario(router: Router, h: H): Promise<boolean> {
  if (!isDp(h.name)) return false;
  const n = h.name.replace(/-(dark|small)$/, "");
  const { waitFor, sleep, path } = h;
  const wc = useWcStore();
  const ws = useWorkspaceStore();
  const view = useWsViewStore();
  const settings = useSettingsStore();
  const pt = usePatchStore();
  const dp = useDpStore();
  const pod = usePodStore();
  const cf = useConflictStore();
  await waitFor(() => wc.snap(path) || wc.errors[path]);
  await waitFor(() => ws.currentPath === path);
  const click = (sel: string, text?: string) => {
    const els = [...document.querySelectorAll<HTMLElement>(sel)];
    (text ? els.find((e) => e.textContent?.includes(text)) : els[0])?.click();
  };
  const pick = async (file: string) => {
    view.selected = [file];
    view.focus = file;
    view.anchor = file;
    await waitFor(() => document.querySelector(".dv"));
    await sleep(160);
  };
  const place = (g: number) => document.querySelector(`.dv-row[data-g="${g}"]`);
  const hover = async (g: number) => {
    await waitFor(() => place(g));
    place(g)!.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    await sleep(200);
  };

  if (n.startsWith("dp-cf")) {
    await router.replace({ name: "conflict", query: { file: cfd.CF_HANDLER } });
    await waitFor(() => cf.get(path, cfd.CF_HANDLER)?.phase === "ready");
    await sleep(200);
    if (n === "dp-cf-unset") settings.extTools.diff_tool = "none";
    if (n === "dp-cf-unset") {
      await settings.setExtTools({ diff_tool: "none", merge_tool: "same" });
      click(".cfx-btn");
    }
    if (n === "dp-cf-wait" || n === "dp-cf-done" || n === "dp-cf-left") {
      await dp.detect();
      click(".cfx-btn");
      if (n !== "dp-cf-wait") await waitFor(() => Object.values(dp.merges).some((m) => m.phase !== "waiting"), 8000);
      await sleep(300);
    }
    return true;
  }

  if (n.startsWith("dp-ex-set") || n === "dp-ex-menu") {
    await router.replace({ name: "settings", query: { section: "ext" } });
    await waitFor(() => document.getElementById("st-ext"));
    await dp.detect();
    await sleep(200);
    if (n === "dp-ex-set-custom" || n === "dp-ex-set-err") {
      await settings.setExtTools({ diff_tool: "custom", merge_tool: "same", custom_diff: n === "dp-ex-set-err" ? 'meld "$LEFT"' : 'meld "$LEFT" "$RIGHT"', custom_merge: "" });
      await sleep(120);
      if (n === "dp-ex-set-err") {
        const input = document.querySelector<HTMLInputElement>(".ext-f input");
        input?.focus();
        input?.blur();
      }
    }
    if (n === "dp-ex-menu") click("#st-ext .ext-dd .btn");
    if (n === "dp-ex-set") await settings.setExtTools({ diff_tool: "kaleidoscope", merge_tool: "same" });
    return true;
  }

  // ---- workspace ----
  await router.replace("/workspace");
  await waitFor(() => document.querySelector(".ws-row"));
  switch (n) {
    case "dp-opt-menu":
      await pick(F_CTRL);
      click('button[aria-label="差异选项"]');
      break;
    case "dp-ws-strip":
      await settings.setDiffOptions({ ignore_space: true });
      await pick(F_CTRL);
      await waitFor(() => document.querySelector(".dp-strip"));
      break;
    case "dp-ws-only":
      await settings.setDiffOptions({ ignore_space: true });
      await pick(F_RULE);
      await waitFor(() => document.querySelector(".dpw-only"));
      break;
    case "dp-ws-eol":
      await pick(F_POM);
      await waitFor(() => document.querySelector(".dp-eol"));
      break;
    case "dp-ws-eol-on":
      await settings.setDiffOptions({ ignore_eol: true });
      await pick(F_POM);
      await waitFor(() => document.querySelector(".dp-strip"));
      break;
    case "dp-invisible":
      settings.setShowInvisible(true);
      await pick(F_CTRL);
      break;
    case "dp-hk-hover":
      await pick(F_FEE);
      await hover(2);
      break;
    case "dp-hk-kbd": {
      await pick(F_FEE);
      const dv = document.querySelector<HTMLElement>(".dv");
      dv?.focus();
      for (let i = 0; i < 3; i++) dv?.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", altKey: true, bubbles: true }));
      await sleep(200);
      break;
    }
    case "dp-hk-off":
      await settings.setDiffOptions({ ignore_space: true });
      await pick(F_FEE);
      await hover(1);
      click(".dp-hk.show");
      await sleep(150);
      break;
    case "dp-hk-done":
    case "dp-hk-stale":
      await pick(F_FEE);
      await hover(1);
      click(".dp-hk.show");
      await waitFor(() => pod.current, 4000);
      await sleep(500);
      break;
    case "dp-hk-last":
      await pick(F_FEE);
      await hover(0);
      click(".dp-hk.show");
      await waitFor(() => pod.current, 4000);
      await sleep(600);
      break;
    case "dp-sv-wc":
    case "dp-sv-secret": {
      if (n === "dp-sv-wc") view.selected = [F_FEE, F_CTRL, F_RULE];
      click('.ws-bar button[title="更多"], .ws-bar .btn[aria-label="更多"]');
      await sleep(120);
      click(".ws-menu .side-menu-item", "把本地改动保存为补丁");
      await waitFor(() => pt.save.phase === "ready");
      if (n === "dp-sv-wc") pt.save.checked = pt.save.checked.filter((p) => p !== F_YML);
      await sleep(200);
      break;
    }
    case "dp-sv-rev":
      await pt.openSave({ kind: "rev", source: { revision: 4821 }, label: "r4821", desc: "「结算手续费按渠道类型取费率」的改动写成补丁文件。可以打到别的分支上，或者发给别人。", defaultName: "settle-center-r4821.patch" });
      await waitFor(() => pt.save.phase === "ready");
      break;
    case "dp-sv-cmp":
      await pt.openSave({ kind: "cmp", source: { compare: { rev_a: 3297, rev_b: 3310, target: null } }, desc: "r3297 到 r3310 之间的差异写成补丁文件。打到 r3297 的代码上，就得到 r3310 的样子。", defaultName: "ops-console-r3297-r3310.patch" });
      await waitFor(() => pt.save.phase === "ready");
      break;
    case "dp-sv-done":
      await pt.openSave({ kind: "wc", source: {}, desc: "", defaultName: "settle-center-r4824-本地改动.patch" });
      await waitFor(() => pt.save.phase === "ready");
      await pt.runSave();
      await sleep(300);
      break;
    case "dp-pt-menu":
      click('.ws-bar .btn[aria-label="更多"], .ws-bar button[title="更多"]');
      break;
    case "dp-pt-load":
    case "dp-pt-ready":
    case "dp-pt-done":
    case "dp-pt-rev":
      void pt.openApply("/Users/linzhiyuan/Downloads/fee-tier-hotfix.patch");
      if (n === "dp-pt-load") break;
      await waitFor(() => pt.apply.phase === "ready");
      if (n === "dp-pt-rev") pt.setReverse(true);
      if (n === "dp-pt-done") {
        await sleep(300);
        await pt.runApply();
        await sleep(500);
      }
      break;
    case "dp-pt-strip":
      void pt.openApply("/Users/linzhiyuan/Downloads/fee-tier-hotfix-strip.patch");
      await waitFor(() => pt.apply.phase === "ready");
      break;
    case "dp-pt-bad":
      void pt.openApply("/Users/linzhiyuan/Downloads/release-notes.txt");
      await waitFor(() => pt.apply.phase === "bad");
      break;
    case "dp-pt-drop":
      pt.dropping = true;
      break;
    case "dp-ex-unset":
    case "dp-ex-none":
      await settings.setExtTools({ diff_tool: "none" });
      await pick(F_FEE);
      click('button[aria-label="用外部工具打开"]');
      await sleep(200);
      break;
    case "dp-ex-open":
    case "dp-ex-fail":
      await pick(F_FEE);
      await dp.detect();
      click('.ws-dh button[aria-haspopup="true"]');
      await sleep(400);
      break;
    default:
      return false;
  }
  return true;
}
