// Demo scenarios of the after-commit tools (npm run dev:mock, ?scenario=rv-/rs-/cmp-/up-/rl-/sv-...).
import type { Router } from "vue-router";
import { useClStore } from "../stores/changelist";
import { useCompareStore } from "../stores/compare";
import { useHistoryStore } from "../stores/history";
import { useMergeStore } from "../stores/merge";
import { useRelocateStore } from "../stores/relocate";
import { useRestoreStore } from "../stores/restore";
import { useRevertStore } from "../stores/revert";
import { useUptoStore } from "../stores/upto";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";

type S = { name: string; board: string; theme?: "light" | "dark"; size?: [number, number] };
export const acScenarios: S[] = [
  { name: "rv-sheet", board: "撤销这次提交：确认面板（after-commit rv-sheet）" },
  { name: "rv-sheet-dark", board: "撤销这次提交：确认面板（深色）", theme: "dark" },
  { name: "rv-sheet-small", board: "撤销这次提交：确认面板（最小窗口）", size: [960, 600] },
  { name: "rv-dry", board: "撤销这次提交：预览（rv-dry）" },
  { name: "rv-dry-dark", board: "撤销这次提交：预览（深色）", theme: "dark" },
  { name: "rv-dry-small", board: "撤销这次提交：预览（最小窗口）", size: [960, 600] },
  { name: "rv-dry-conf", board: "撤销这次提交：预览会有冲突（rv-dry-conf）" },
  { name: "rv-work", board: "撤销这次提交：撤销中（rv-work）" },
  { name: "rv-done", board: "撤销这次提交：完成，提交页说明已填好（rv-done）" },
  { name: "rv-conflict", board: "撤销这次提交：撤销后有冲突（rv-conflict）" },
  { name: "rv-back", board: "撤销这次提交：退回操作前确认（rv-back）" },
  { name: "rv-rej", board: "撤销这次提交：提交被拒（rv-rej）" },
  { name: "rv-blocked", board: "撤销这次提交：有本地改动不能撤销（rv-blocked）" },
  { name: "rs-dlg", board: "恢复到某个版本：确认（rs-dlg）" },
  { name: "rs-dlg-dark", board: "恢复到某个版本：确认（深色）", theme: "dark" },
  { name: "rs-dlg-small", board: "恢复到某个版本：确认（最小窗口）", size: [960, 600] },
  { name: "rs-dlg-local", board: "恢复到某个版本：会覆盖本地改动（rs-dlg-local）" },
  { name: "rs-renamed", board: "恢复到某个版本：这个文件后来改过名（rs-renamed）" },
  { name: "rs-deleted", board: "恢复到某个版本：文件已被删除，重新加回（rs-deleted）" },
  { name: "rs-dir", board: "恢复到某个版本：恢复整个目录（rs-dir）" },
  { name: "rs-done", board: "恢复到某个版本：完成（rs-done）" },
  { name: "cmp-view", board: "比较两个版本（cmp-view）" },
  { name: "cmp-view-dark", board: "比较两个版本（深色）", theme: "dark" },
  { name: "cmp-view-small", board: "比较两个版本（最小窗口）", size: [960, 600] },
  { name: "cmp-working", board: "比较：某个版本和工作副本（cmp-working）" },
  { name: "cmp-empty", board: "比较：两个版本没有区别（cmp-empty）" },
  { name: "cmp-loading", board: "比较：读取中（骨架）" },
  { name: "up-dlg", board: "更新到指定版本：选版本（up-dlg）" },
  { name: "up-dlg-bad", board: "更新到指定版本：版本号不对（up-dlg-bad）" },
  { name: "up-menu", board: "更新到指定版本：状态舱更新菜单" },
  { name: "up-done", board: "更新到指定版本：完成（up-done）" },
  { name: "up-pinned", board: "停在 rN：状态舱和侧栏（up-pinned）" },
  { name: "up-pinned-dark", board: "停在 rN：状态舱和侧栏（深色）", theme: "dark" },
  { name: "up-pinned-small", board: "停在 rN：状态舱和侧栏（最小窗口）", size: [960, 600] },
  { name: "up-pinned-hist", board: "停在 rN：历史里的新提交（up-pinned-hist）" },
  { name: "up-latest", board: "停在 rN：回到最新（up-latest）" },
  { name: "rl-dlg", board: "服务器地址变了：对话框（rl-dlg）" },
  { name: "rl-dlg-dark", board: "服务器地址变了：对话框（深色）", theme: "dark" },
  { name: "rl-dlg-small", board: "服务器地址变了：对话框（最小窗口）", size: [960, 600] },
  { name: "rl-checking", board: "服务器地址变了：检查中（rl-checking）" },
  { name: "rl-ok", board: "服务器地址变了：可以改（rl-ok）" },
  { name: "rl-mismatch", board: "服务器地址变了：不是同一个仓库（rl-mismatch）" },
  { name: "rl-unreach", board: "服务器地址变了：连不上新地址（rl-unreach）" },
  { name: "rl-done", board: "服务器地址变了：完成（rl-done）" },
  { name: "rl-err", board: "服务器地址变了：没能改成（rl-err）" },
  { name: "sv-commit", board: "存东西统一：提交页按分组（sv-commit）" },
  { name: "sv-commit-dark", board: "存东西统一：提交页按分组（深色）", theme: "dark" },
  { name: "sv-commit-small", board: "存东西统一：提交页按分组（最小窗口）", size: [960, 600] },
  { name: "sv-workspace", board: "存东西统一：工作区文件行上的分组标记（sv-workspace）" },
  { name: "sv-settings", board: "存东西统一：设置里的时光机和贮藏（sv-settings）" },
];

/** Scenarios that need an untouched working copy. */
export const AC_CLEAN = ["rv-sheet", "rv-dry", "rv-dry-conf", "rv-work", "rv-done", "rv-conflict", "rv-back", "rv-rej", "rs-dlg", "rs-renamed", "rs-deleted", "rs-dir", "rs-done", "cmp-view", "cmp-working", "cmp-empty", "cmp-loading", "up-dlg", "up-dlg-bad", "up-menu", "up-done", "up-pinned", "up-pinned-hist", "up-latest", "rl-dlg", "rl-checking", "rl-ok", "rl-mismatch", "rl-unreach", "rl-done", "rl-err"];
export const isAc = (n: string) => /^(rv|rs|cmp|up|rl|sv)-/.test(n);

interface H {
  waitFor: (c: () => unknown, ms?: number) => Promise<void>;
  sleep: (ms: number) => Promise<unknown>;
  path: string;
  name: string;
}

/** Returns true when the name was handled. */
export async function runAcScenario(router: Router, h: H): Promise<boolean> {
  const n = h.name;
  if (!isAc(n)) return false;
  const { waitFor, sleep, path } = h;
  const wc = useWcStore();
  const ws = useWorkspaceStore();
  const rv = useRevertStore();
  const rs = useRestoreStore();
  const cmp = useCompareStore();
  const up = useUptoStore();
  const rl = useRelocateStore();
  const mg = useMergeStore();
  const hs = useHistoryStore();
  await waitFor(() => wc.snap(path) || wc.errors[path]);
  await waitFor(() => ws.currentPath === path);
  const toHistory = async (file?: string) => {
    await router.replace(file ? { path: "/history", query: { path: file } } : "/history");
    await waitFor(() => document.querySelector(".h2-lg"));
    await sleep(120);
  };
  const FILE = "src/views/TemplateList.vue";
  const side = (rev: number | "WORKING") => ({ rev, author: "高远", date: "2026-12-16T09:12:00.000000Z" });
  const revert = async (rev = 4821) => {
    await toHistory();
    hs.selected = rev;
    await rv.open([rev]);
    await waitFor(() => rv.panel.prePhase === "ready");
  };
  switch (n.replace(/-(dark|small)$/, "")) {
    case "rv-sheet":
      await revert();
      break;
    case "rv-dry":
    case "rv-dry-conf":
      await revert();
      await rv.openPreview();
      await waitFor(() => rv.panel.pvPhase === "ready");
      break;
    case "rv-blocked":
      await revert();
      break;
    case "rv-work":
      await revert();
      void rv.run();
      await sleep(300);
      break;
    case "rv-done":
    case "rv-conflict":
    case "rv-back":
    case "rv-rej":
      await revert();
      await rv.run();
      await waitFor(() => mg.recordOf(path));
      await sleep(400);
      if (n === "rv-back") mg.askUndo(mg.recordOf(path)?.snapshotId);
      if (n === "rv-rej") {
        await waitFor(() => document.querySelector(".cm-submit:not(.dis)"));
        (document.querySelector(".cm-submit") as HTMLElement | null)?.click();
      }
      break;
    case "rs-dlg":
    case "rs-dlg-local":
    case "rs-renamed":
    case "rs-deleted":
    case "rs-done":
      await toHistory(FILE);
      await rs.open(FILE, 4815, "高远");
      await waitFor(() => rs.dlg.phase === "ready");
      await sleep(250);
      if (n === "rs-done") {
        await rs.run();
        await sleep(300);
      }
      break;
    case "rs-dir":
      await toHistory("src/views");
      await rs.open("src/views", 4815, "高远");
      await waitFor(() => rs.dlg.phase === "ready");
      await sleep(250);
      break;
    case "cmp-view":
    case "cmp-working":
    case "cmp-empty":
    case "cmp-loading":
      await toHistory();
      void cmp.open(side(4815), side(n === "cmp-working" ? "WORKING" : 4821));
      if (n !== "cmp-loading") {
        await waitFor(() => cmp.st.phase === "ready");
        await sleep(300);
      }
      break;
    case "up-dlg":
    case "up-dlg-bad":
    case "up-menu":
      if (n === "up-menu") {
        await waitFor(() => document.querySelector(".sb-c"));
        (document.querySelector(".sb-c") as HTMLElement | null)?.click();
        break;
      }
      await up.openDialog();
      await waitFor(() => !up.dlg.loading);
      if (n === "up-dlg-bad") up.dlg.text = "99999";
      else up.pick(4815);
      break;
    case "up-done":
      await up.openDialog(4815);
      await waitFor(() => !up.dlg.loading);
      await up.run();
      await sleep(300);
      break;
    case "up-pinned":
    case "up-pinned-hist":
      await up.refreshPinned(path);
      await waitFor(() => up.pinnedCur);
      if (n === "up-pinned-hist") await toHistory();
      break;
    case "up-latest":
      await up.refreshPinned(path);
      await up.backToLatest();
      await sleep(300);
      break;
    case "rl-dlg":
      rl.open();
      break;
    case "rl-checking":
    case "rl-ok":
    case "rl-mismatch":
    case "rl-unreach":
    case "rl-done":
    case "rl-err":
      rl.open();
      rl.dlg.text = n === "rl-mismatch" ? "svn://other.example.com/payments" : n === "rl-unreach" ? "svn://repo.invalid/commerce" : "svn://repo.example.com/commerce";
      if (n !== "rl-checking") await waitFor(() => rl.dlg.phase !== "checking" && rl.dlg.phase !== "idle", 3000);
      else await sleep(700);
      if (n === "rl-done" || n === "rl-err") {
        await rl.run();
        await sleep(300);
      }
      break;
    case "sv-commit": {
      await router.replace("/commit");
      await waitFor(() => document.querySelector(".cm-scroll"));
      useClStore().view = "group";
      await sleep(250);
      break;
    }
    case "sv-workspace":
      await router.replace("/workspace");
      await waitFor(() => document.querySelector(".ws-row"));
      break;
    case "sv-settings":
      await router.replace("/settings");
      await waitFor(() => document.getElementById("st-stash"));
      document.getElementById("st-stash")?.scrollIntoView({ block: "center" });
      break;
    default:
      return false;
  }
  return true;
}
