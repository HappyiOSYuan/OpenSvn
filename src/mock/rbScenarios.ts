// Demo scenarios of the repository browser (npm run dev:mock, ?scenario=rb-...).
import type { Router } from "vue-router";
import { usePodStore } from "../stores/pod";
import { useRepoStore } from "../stores/repo";
import { useFilesStore } from "../stores/files";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";
import { isRb, RB_ROOT } from "./rbData";

type S = { name: string; board: string; theme?: "light" | "dark"; size?: [number, number] };
const b = (name: string, board: string): S[] => [
  { name, board },
  { name: `${name}-dark`, board: `${board}（深色）`, theme: "dark" },
  { name: `${name}-small`, board: `${board}（最小窗口）`, size: [960, 600] },
];
export const rbScenarios: S[] = [
  ...b("rb-browse", "仓库浏览器：浏览目录，选中一个文件看预览"),
  ...b("rb-loading", "仓库浏览器：读取目录（骨架）"),
  ...b("rb-dir", "仓库浏览器：选中目录（属性、历史）"),
  ...b("rb-expand", "仓库浏览器：展开多层"),
  { name: "rb-hist", board: "仓库浏览器：历史页签" },
  { name: "rb-props", board: "仓库浏览器：属性页签（svn:mergeinfo 折叠）" },
  { name: "rb-pv-img", board: "预览：图片" },
  { name: "rb-pv-bin", board: "预览：二进制文件" },
  { name: "rb-pv-big", board: "预览：超过 1 MB 只取前 1 MB" },
  ...b("rb-blame", "展开：逐行追溯"),
  ...b("rb-past", "过去的版本 r4700：整窗褪色"),
  { name: "rb-rev-pop", board: "版本选择弹层" },
  { name: "rb-multi", board: "多选：选择条" },
  { name: "rb-menu", board: "右键菜单：文件" },
  { name: "rb-menu-dir", board: "右键菜单：目录" },
  ...b("rb-mkdir", "新建目录：编辑行"),
  { name: "rb-mkdir-err", board: "新建目录：重名" },
  ...b("rb-mkdir-msg", "新建目录：提交说明弹层"),
  { name: "rb-mkdir-done", board: "新建目录：已提交" },
  { name: "rb-rename", board: "改名：编辑行" },
  ...b("rb-delete", "删除：对话框"),
  { name: "rb-delete-done", board: "删除：已删除，可以恢复" },
  ...b("rb-move", "移动：对话框"),
  ...b("rb-branch", "新建分支：对话框"),
  { name: "rb-branch-past", board: "新建分支：从过去的版本" },
  { name: "rb-rej-authz", board: "服务器拒绝：没有权限" },
  { name: "rb-rej-hook", board: "服务器拒绝：钩子" },
  { name: "rb-stale", board: "这一层刚被别人改过" },
  { name: "rb-lock", board: "加锁：对话框" },
  { name: "rb-lock-other", board: "别人锁着：强制解锁" },
  ...b("rb-co", "检出：深度"),
  { name: "rb-co-past", board: "检出：过去的版本" },
  ...b("rb-import", "导入：预览"),
  { name: "rb-import-run", board: "导入：进行中" },
  ...b("rb-export", "导出：对话框"),
  { name: "rb-export-run", board: "导出：进行中" },
  ...b("rb-bm-add", "添加仓库书签"),
  { name: "rb-bm-del", board: "删除书签" },
  { name: "rb-bm-empty", board: "没有书签" },
  { name: "rb-bm-hidden", board: "隐藏书签后可以撤销" },
  { name: "rb-err-denied", board: "读取失败：没有权限" },
  { name: "rb-big", board: "5000 项的目录（虚拟滚动）" },
  ...b("rb-files-excl", "全部文件：已排除的目录"),
  { name: "rb-files-excl-dlg", board: "全部文件：排除对话框" },
  { name: "rb-files-fetch-dlg", board: "全部文件：取回对话框" },
  { name: "rb-files-copy-dlg", board: "全部文件：复制对话框" },
];

interface H {
  waitFor: (c: () => unknown, ms?: number) => Promise<void>;
  sleep: (ms: number) => Promise<unknown>;
  path: string;
  name: string;
}

export async function runRbScenario(router: Router, h: H): Promise<boolean> {
  if (!isRb(h.name)) return false;
  const n = h.name.replace(/-(dark|small)$/, "");
  const { waitFor, sleep } = h;
  const repo = useRepoStore();
  const pod = usePodStore();
  const ws = useWorkspaceStore();
  const wc = useWcStore();
  const files = useFilesStore();
  const click = (sel: string, text?: string) => {
    const els = [...document.querySelectorAll<HTMLElement>(sel)];
    (text ? els.find((e) => e.textContent?.includes(text)) : els[0])?.click();
  };
  const F = "trunk/src/modules/settlement/fee";

  if (n.startsWith("rb-files")) {
    await waitFor(() => ws.currentPath === h.path);
    await router.replace("/workspace");
    await waitFor(() => wc.snap(h.path));
    await waitFor(() => document.querySelector(".ws-bar"));
    click(".vseg button", "全部文件");
    await waitFor(() => document.querySelector(".fscroll .fr"));
    await sleep(300);
    if (n !== "rb-files-excl") {
      const target = n === "rb-files-copy-dlg" ? "README.md" : "archive";
      files.openDialog({ kind: n === "rb-files-excl-dlg" ? "exclude" : n === "rb-files-fetch-dlg" ? "fetch" : "wccopy", path: target });
    }
    return true;
  }

  if (n === "rb-bm-empty") {
    await router.replace("/repo");
    await repo.loadBookmarks();
    return true;
  }
  await repo.loadBookmarks();
  await router.replace("/repo");
  await waitFor(() => document.querySelector(".ws-bar"));
  if (n === "rb-loading") {
    void repo.openBookmark(RB_ROOT);
    await sleep(600);
    return true;
  }
  const big = n === "rb-big";
  const id = big ? "svn://10.20.8.14:3690/ops-console" : RB_ROOT;
  await repo.openBookmark(id, big ? { dir: "exports" } : { dir: "trunk" });
  await waitFor(() => repo.dirs[repo.dir]?.phase === "ready" || repo.dirs[repo.dir]?.phase === "error");
  const open = async (p: string) => {
    await repo.toggle(p, true);
    await waitFor(() => repo.dirs[p]?.phase === "ready");
  };
  const deep = async () => {
    for (const p of ["trunk/src", "trunk/src/modules", "trunk/src/modules/settlement", F]) await open(p);
  };

  switch (n) {
    case "rb-browse":
      await deep();
      repo.select(`${F}/SettlementFeeCalculator.java`);
      await sleep(500);
      break;
    case "rb-expand":
      await deep();
      await open("trunk/assets");
      await open("trunk/assets/templates");
      break;
    case "rb-dir":
      repo.select("trunk/src");
      repo.setTab("props");
      await sleep(400);
      break;
    case "rb-hist":
      await deep();
      repo.select(`${F}/SettlementFeeCalculator.java`);
      repo.setTab("hist");
      await sleep(500);
      break;
    case "rb-props":
      await deep();
      repo.select("trunk/src/modules/settlement");
      repo.setTab("props");
      await sleep(500);
      break;
    case "rb-pv-img":
      await open("trunk/assets");
      await open("trunk/assets/brand");
      repo.select("trunk/assets/brand/settle-logo.svg");
      await sleep(600);
      break;
    case "rb-pv-bin":
      await open("trunk/assets");
      await open("trunk/assets/templates");
      repo.select("trunk/assets/templates/对账报表样例.xlsx");
      await sleep(500);
      break;
    case "rb-pv-big":
      await open("trunk/data");
      repo.select("trunk/data/settle-sample-2026.csv");
      await sleep(500);
      break;
    case "rb-blame":
      await deep();
      repo.select(`${F}/SettlementFeeCalculator.java`);
      await sleep(300);
      repo.setWide("blame");
      await sleep(600);
      break;
    case "rb-past":
      await deep();
      await repo.setRev(4700);
      await sleep(500);
      break;
    case "rb-rev-pop":
      click("[data-rev-btn] .btn");
      await sleep(500);
      break;
    case "rb-multi":
      await deep();
      repo.select(`${F}/FeeRuleTemplate.java`);
      repo.select(`${F}/SettlementFeeCalculator.java`, { additive: true });
      break;
    case "rb-menu":
    case "rb-menu-dir": {
      await deep();
      const p = n === "rb-menu" ? `${F}/SettlementFeeCalculator.java` : F;
      repo.select(p);
      await sleep(200);
      const el = document.querySelector<HTMLElement>(`.rb-r[title="${p}"]`);
      const r = el?.getBoundingClientRect();
      el?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: (r?.left ?? 0) + 120, clientY: (r?.top ?? 0) + 14 }));
      break;
    }
    case "rb-mkdir":
    case "rb-mkdir-err":
    case "rb-mkdir-msg":
    case "rb-mkdir-done":
    case "rb-rej-authz":
    case "rb-rej-hook":
    case "rb-stale":
      await open("trunk/src");
      repo.select(null);
      repo.startMkdir("trunk/src");
      await sleep(250);
      if (n === "rb-mkdir") break;
      if (n === "rb-mkdir-err" && repo.edit) repo.edit.val = "src";
      else if (repo.edit) repo.edit.val = "api";
      repo.submitEdit();
      await sleep(200);
      if (n === "rb-mkdir-err" || n === "rb-mkdir-msg") break;
      await repo.commitEdit();
      await sleep(400);
      if (n === "rb-rej-authz" || n === "rb-rej-hook") repo.openDialog({ kind: "reject" });
      break;
    case "rb-rename":
      await deep();
      repo.startRename(`${F}/FeeRuleTemplate.java`);
      break;
    case "rb-delete":
      await deep();
      repo.select(`${F}/FeeRuleTemplate.java`);
      repo.openDialog({ kind: "delete", paths: [`${F}/FeeRuleTemplate.java`] });
      break;
    case "rb-delete-done":
      await deep();
      await repo.doDelete([`${F}/FeeRuleTemplate.java`], "删除 FeeRuleTemplate.java");
      await sleep(500);
      break;
    case "rb-move":
      await deep();
      repo.select(`${F}/FeeRuleTemplate.java`);
      repo.openDialog({ kind: "move", paths: [`${F}/FeeRuleTemplate.java`], dest: "trunk/src/modules/settlement/clearing", copy: false });
      await sleep(600);
      break;
    case "rb-branch":
      repo.select("trunk");
      repo.openDialog({ kind: "copy", path: "trunk", as: "branch" });
      break;
    case "rb-branch-past":
      await repo.setRev(4700);
      repo.openDialog({ kind: "copy", path: "trunk", as: "branch" });
      break;
    case "rb-lock":
    case "rb-lock-other":
      await open("trunk/assets");
      await open("trunk/assets/templates");
      if (n === "rb-lock") {
        repo.select("trunk/assets/templates/对账报表样例.xlsx");
        repo.openDialog({ kind: "lock", path: "trunk/assets/templates/对账报表样例.xlsx" });
      } else {
        repo.select("trunk/assets/templates/结算单模板.xlsx");
        repo.openDialog({ kind: "break", path: "trunk/assets/templates/结算单模板.xlsx", owner: "陈思琪", comment: "改结算单格式，先别动" });
      }
      break;
    case "rb-co":
      repo.select("trunk");
      repo.openCheckout("trunk");
      await sleep(400);
      break;
    case "rb-co-past":
      await repo.setRev(4700);
      repo.openCheckout("trunk");
      await sleep(400);
      break;
    case "rb-import":
    case "rb-import-run":
      repo.openDialog({ kind: "import", dest: "trunk", local: "/Users/linzhiyuan/work/risk-engine" });
      await sleep(700);
      if (n === "rb-import-run") {
        click(".dlg-f .btn.pri");
        await sleep(500);
      }
      break;
    case "rb-export":
    case "rb-export-run":
      repo.openDialog({ kind: "export", url: repo.urlFor("trunk"), file: false, name: "trunk", rev: null, fromHistory: null });
      await sleep(500);
      if (n === "rb-export-run") {
        click(".dlg-f .btn.pri");
        await sleep(400);
      }
      break;
    case "rb-bm-add":
      repo.openDialog({ kind: "bm-add" });
      break;
    case "rb-bm-del":
      repo.openDialog({ kind: "bm-del", id: "https://svn.yunhe-tech.cn/repos/design-assets" });
      break;
    case "rb-bm-hidden":
      await repo.hideBookmark("svn://repo.internal/commerce/member-points");
      break;
    case "rb-err-denied":
      await open("trunk");
      await repo.cd("trunk/src");
      await sleep(300);
      break;
    case "rb-big":
      await sleep(400);
      break;
    default:
      break;
  }
  void pod;
  return true;
}
