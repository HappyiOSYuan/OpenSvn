// Demo scenarios of the update preview (npm run dev:mock, ?scenario=upf-...). The ids follow DesignMockups/update-preflight/index.html?state= (with the upf- prefix).
import type { Router } from "vue-router";
import type { PreflightChoice } from "../api/types";
import { useHistoryStore } from "../stores/history";
import { usePodStore } from "../stores/pod";
import { useTmStore } from "../stores/timemachine";
import { useUpfStore } from "../stores/upf";
import { useUptoStore } from "../stores/upto";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";
import { F, isUpf } from "./upfData";

type S = { name: string; board: string; theme?: "light" | "dark"; size?: [number, number] };
const b = (id: string, board: string, variants = true): S[] =>
  variants
    ? [
        { name: `upf-${id}`, board },
        { name: `upf-${id}-dark`, board: `${board}（深色）`, theme: "dark" },
        { name: `upf-${id}-small`, board: `${board}（最小窗口）`, size: [960, 600] },
      ]
    : [{ name: `upf-${id}`, board }];
const LIST: [string, string][] = [
  ["idle", "更新前预告：状态舱提前说你也改过 7 个文件"],
  ["menu", "更新前预告：更新菜单里的「先看看会和哪些文件冲突」"],
  ["checking", "更新前预告：正在看服务器上改了什么"],
  ["check-failed", "更新前预告：没能检查"],
  ["none-manual", "更新前预告：手动检查，没有两边都改的文件"],
  ["sheet", "更新前预告：预告浮层，全部更新后再看"],
  ["sheet-text", "更新前预告：展开文本，两边对照"],
  ["sheet-text-mine", "更新前预告：展开文本，我的改动"],
  ["sheet-bin", "更新前预告：展开二进制"],
  ["sheet-prop", "更新前预告：展开属性"],
  ["sheet-move", "更新前预告：服务器删了或搬走了"],
  ["sheet-missing", "更新前预告：你本地删了"],
  ["sheet-pick", "更新前预告：逐个选过"],
  ["sheet-batch", "更新前预告：勾选后批量设"],
  ["sheet-oldconf", "更新前预告：还有旧冲突"],
  ["running", "更新前预告：正在更新"],
  ["pod-conflict", "更新前预告：更新后还有冲突（状态舱）"],
  ["result-conflict", "更新前预告：结果说明，还有冲突"],
  ["result-clean", "更新前预告：结果说明，没有冲突（撤销形态）"],
  ["result-note", "更新前预告：结果说明，有没做到的"],
  ["tm-undo", "更新前预告：撤销更新，有冲突也可以"],
  ["history", "更新前预告：历史里「你也改过 N 个」"],
  ["history-file", "更新前预告：历史里文件标「你本地也改了」"],
  ["commit-kept", "更新前预告：提交页提醒以本地为准的文件"],
  ["settings", "更新前预告：设置里先提示 / 直接更新"],
];
export const upfScenarios: S[] = LIST.flatMap(([id, board]) => b(id, board));

type H = { waitFor: (cond: () => unknown, ms?: number) => Promise<void>; sleep: (ms: number) => Promise<unknown>; path: string; name: string };

export async function runUpfScenario(router: Router, h: H): Promise<boolean> {
  if (!isUpf(h.name)) return false;
  const n = h.name.replace(/-(dark|small)$/, "").replace(/^upf-/, "");
  const { waitFor, sleep, path } = h;
  const ws = useWorkspaceStore();
  const wc = useWcStore();
  const upf = useUpfStore();
  const upto = useUptoStore();
  const tm = useTmStore();
  const hs = useHistoryStore();
  const pod = usePodStore();
  const q = <T extends Element = HTMLElement>(sel: string) => document.querySelector<T>(sel);
  await waitFor(() => ws.currentPath === path);

  const toWork = async () => {
    await router.replace("/workspace");
    await waitFor(() => wc.snap(path));
    await waitFor(() => q(".ws-row"));
    await waitFor(() => wc.snap(path)?.incoming?.both);
    await sleep(300);
  };
  const open = async () => {
    await toWork();
    void upto.updateLatest();
    await waitFor(() => upf.panel.open);
    await sleep(500);
  };
  const file = (p: string) => upf.files.find((f) => f.path === p)!;
  const choose = (m: Record<string, PreflightChoice>) => Object.entries(m).forEach(([p, c]) => upf.setChoice(file(p), c));
  const mixed: Record<string, PreflightChoice> = { [F.fee]: "local", [F.logo]: "server", [F.ctrl]: "server", [F.legacy]: "local" };
  const all: Record<string, PreflightChoice> = { [F.fee]: "local", [F.yml]: "server", [F.logo]: "server", [F.ctrl]: "server", [F.prop]: "local", [F.legacy]: "server", [F.pom]: "later" };
  const done = async (m: Record<string, PreflightChoice>) => {
    await open();
    choose(m);
    await sleep(200);
    void upf.run();
    await waitFor(() => wc.updateResult?.kind === "choices");
    await sleep(700);
  };

  switch (n) {
    case "idle":
      await toWork();
      break;
    case "menu":
      await toWork();
      q<HTMLElement>(".pod .sb-c")?.click();
      await waitFor(() => q(".pod-up-menu"));
      await sleep(300);
      break;
    case "checking":
    case "check-failed":
      await toWork();
      void upto.updateLatest();
      await sleep(n === "checking" ? 400 : 900);
      break;
    case "none-manual":
      await toWork();
      void upto.updateLatest({ manual: true });
      await sleep(700);
      break;
    case "sheet":
    case "sheet-oldconf":
      await open();
      break;
    case "sheet-text":
    case "sheet-text-mine":
      await open();
      upf.toggleRow(file(F.fee));
      if (n === "sheet-text-mine") upf.panel.tab[F.fee] = "local";
      await sleep(900);
      break;
    case "sheet-bin":
      await open();
      upf.toggleRow(file(F.logo));
      await sleep(900);
      break;
    case "sheet-prop":
      await open();
      upf.toggleRow(file(F.prop));
      await sleep(900);
      break;
    case "sheet-move":
      await open();
      upf.toggleRow(file(F.ctrl));
      await sleep(900);
      break;
    case "sheet-missing":
      await open();
      upf.toggleRow(file(F.legacy));
      await sleep(900);
      break;
    case "sheet-pick":
      await open();
      choose(mixed);
      await sleep(500);
      break;
    case "sheet-batch":
      await open();
      choose({ [F.fee]: "local" });
      upf.toggleSel(F.fee);
      upf.toggleSel(F.yml);
      upf.toggleSel(F.ctrl);
      await sleep(300);
      q<HTMLElement>(".upf-bat")?.click();
      await sleep(400);
      break;
    case "running":
      await open();
      choose(mixed);
      void upf.run();
      await sleep(1200);
      break;
    case "pod-conflict":
      await done(mixed);
      break;
    case "result-conflict":
      await done(mixed);
      upf.openResult(path);
      await sleep(600);
      break;
    case "result-clean":
      await done(all);
      pod.freeze(true);
      break;
    case "result-note":
      await done({ [F.fee]: "local", [F.ctrl]: "local", [F.logo]: "server" });
      upf.openResult(path);
      await sleep(600);
      break;
    case "tm-undo": {
      await done(mixed);
      const id = wc.updateResult?.result.snapshot_id;
      if (id) await tm.openDrawer({ snapId: id, step: "undo" });
      await sleep(600);
      break;
    }
    case "history":
    case "history-file":
      await toWork();
      await router.replace({ name: "history", query: { incoming: "1" } });
      await waitFor(() => q(".h2-lg.inc"));
      await waitFor(() => upf.overlapTotal(path));
      if (n === "history-file") {
        hs.selected = 4827;
        await waitFor(() => q(".h2-files .h2-tr"));
      }
      await sleep(600);
      break;
    case "commit-kept":
      await toWork();
      await upf.loadKept(path);
      await router.replace("/commit");
      await waitFor(() => q(".cm-tr.file"));
      await sleep(700);
      break;
    case "settings":
      await router.replace("/settings");
      await waitFor(() => q("#st-update"));
      q("#st-update")?.scrollIntoView({ block: "start" });
      await sleep(400);
      break;
    default:
      return false;
  }
  return true;
}
