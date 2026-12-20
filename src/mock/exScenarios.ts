// Demo scenarios of image comparison, the timeline, the command log, "open in terminal" and quick look
// (npm run dev:mock, ?scenario=ex-...). The ids follow DesignMockups/extras/index.html?state= (with the ex- prefix).
import type { Router } from "vue-router";
import { useCmdlogStore } from "../stores/cmdlog";
import { useCompareStore } from "../stores/compare";
import { useExtrasStore } from "../stores/extras";
import { useHistoryStore } from "../stores/history";
import { useRepoStore } from "../stores/repo";
import { useTimelineStore, type LaneSpec } from "../stores/timeline";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";
import { useWsViewStore } from "../stores/wsView";
import * as fx from "./exData";
import { isEx } from "./exData";
import { RB_ROOT } from "./rbData";

type S = { name: string; board: string; theme?: "light" | "dark"; size?: [number, number] };
const b = (id: string, board: string): S[] => [
  { name: `ex-${id}`, board },
  { name: `ex-${id}-dark`, board: `${board}（深色）`, theme: "dark" },
  { name: `ex-${id}-small`, board: `${board}（最小窗口）`, size: [960, 600] },
];
const LIST: [string, string][] = [
  ["img-side", "图片对比：并排"], ["img-slide", "图片对比：滑块"], ["img-blink", "图片对比：闪烁"], ["img-diff", "图片对比：差异"],
  ["img-size", "图片对比：尺寸、格式都变了"], ["img-size-slide", "图片对比：尺寸不同，滑块"], ["img-size-diff", "图片对比：尺寸不同，差异"],
  ["img-zoom", "图片对比：100%"], ["img-bg", "图片对比：黑色背景"], ["img-svg", "图片对比：SVG 图像"], ["img-svg-src", "图片对比：SVG 源码"],
  ["img-new", "图片对比：新增的图片"], ["img-psd", "图片对比：PSD 只比信息"], ["img-hist", "图片对比：历史"], ["img-cmp", "图片对比：比较"],
  ["img-rb", "图片对比：仓库浏览器预览"], ["img-rb-cmp", "图片对比：仓库浏览器展开"],
  ["tl-entry", "时间线：入口"], ["tl-one", "时间线：一个文件"], ["tl-hover", "时间线：悬停"], ["tl-move", "时间线：改名"], ["tl-local", "时间线：本地改动"],
  ["tl-add", "时间线：添加"], ["tl-multi", "时间线：几个文件"], ["tl-branch", "时间线：分支点"], ["tl-del", "时间线：删除"], ["tl-author", "时间线：只看一个作者"],
  ["tl-pick", "时间线：选两个点"], ["tl-dir", "时间线：目录"], ["tl-30", "时间线：最近 30 天"], ["tl-dense", "时间线：提交很多"], ["tl-legend", "时间线：图例"],
  ["tl-loading", "时间线：第一次读"],
  ["log-list", "命令记录：失败的一条"], ["log-ok", "命令记录：成功的提交"], ["log-mask", "命令记录：密码打码"], ["log-url", "命令记录：地址里的密码"], ["log-bin", "命令记录：二进制输出"],
  ["log-run", "命令记录：正在运行"], ["log-slow", "命令记录：超过 10 秒"], ["log-search", "命令记录：搜索"], ["log-note", "命令记录：写备注"], ["log-wc", "命令记录：只看一个工作副本"],
  ["log-err", "命令记录：报错里的链接"], ["log-export", "命令记录：导出"], ["log-set", "命令记录：设置"], ["log-clear", "命令记录：清空"], ["log-empty", "命令记录：空"],
  ["term-wc", "终端：侧栏右键"], ["term-more", "终端：更多"], ["term-file", "终端：文件右键"], ["term-done", "终端：已打开"], ["term-set", "终端：设置"], ["term-miss", "终端：找不到"],
  ["ql-mac", "快速查看：macOS"], ["ql-mac-repo", "快速查看：macOS 仓库文件"], ["qlw-text", "快速查看：Windows 文本"], ["qlw-img", "快速查看：Windows 图片"],
  ["qlw-pdf", "快速查看：Windows PDF"], ["qlw-none", "快速查看：Windows 不能预览"], ["qlw-menu", "快速查看：右键菜单"],
];
export const exScenarios: S[] = LIST.flatMap(([id, board]) => b(id, board));

type H = { waitFor: (cond: () => unknown, ms?: number) => Promise<void>; sleep: (ms: number) => Promise<unknown>; path: string; name: string };
const wcSpec = (rel: string): LaneSpec => ({ key: `wc:${rel || "."}`, target: rel || ".", wcPath: rel || "." });
const urlSpec = (url: string): LaneSpec => ({ key: `url:${url}`, target: { url } });
const REL = "https://svn.yunhe-tech.cn/repos/settle-center/branches/release-2.6/src/modules/settlement/fee/SettlementFeeCalculator.java";

export async function runExScenario(router: Router, h: H): Promise<boolean> {
  if (!isEx(h.name)) return false;
  const n = h.name.replace(/-(dark|small)$/, "").replace(/^ex-/, "");
  const { waitFor, sleep, path } = h;
  const ws = useWorkspaceStore();
  const wc = useWcStore();
  const view = useWsViewStore();
  const ex = useExtrasStore();
  const hs = useHistoryStore();
  const tls = useTimelineStore();
  const log = useCmdlogStore();
  const cmp = useCompareStore();
  const repo = useRepoStore();
  const q = <T extends Element = HTMLElement>(sel: string) => document.querySelector<T>(sel);
  const click = (sel: string, text?: string) => {
    const els = [...document.querySelectorAll<HTMLElement>(sel)];
    (text ? els.find((e) => e.textContent?.includes(text)) : els[0])?.click();
  };
  const ctx = (el: Element | null | undefined, dx = 100, dy = 14) => {
    if (!el) return;
    const r = el.getBoundingClientRect();
    el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + dx, clientY: r.top + dy }));
  };
  const key = (el: Element | null, k: string) => el?.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
  await waitFor(() => ws.currentPath === path);

  // ---- the workspace with a file selected ----
  const toWork = async (file?: string) => {
    await router.replace("/workspace");
    await waitFor(() => wc.snap(path));
    await waitFor(() => q(".ws-row"));
    if (file) {
      view.selected = [file];
      view.focus = file;
      view.anchor = file;
    }
    await sleep(500);
  };
  const toRow = (file: string) => [...document.querySelectorAll<HTMLElement>(".ws-row")].find((r) => r.textContent?.includes(file.split("/").pop() ?? ""));

  if (n.startsWith("img-") && !["img-hist", "img-cmp", "img-rb", "img-rb-cmp"].includes(n)) {
    const file = { "img-size": fx.F_HEADER, "img-size-slide": fx.F_HEADER, "img-size-diff": fx.F_HEADER, "img-svg": fx.F_SVG, "img-svg-src": fx.F_SVG, "img-new": fx.F_WALLET, "img-psd": fx.F_PSD }[n] ?? fx.F_LOGO;
    const mode = { "img-slide": "slide", "img-blink": "blink", "img-diff": "diff", "img-size-slide": "slide", "img-size-diff": "diff" }[n] ?? "side";
    ex.setImg({ mode: mode as "side", bg: n === "img-bg" ? "dark" : "check", align: n === "img-size-diff" ? "fit" : "c", zoom: n === "img-zoom" ? 1 : "fit", subtle: true });
    await toWork(file);
    await waitFor(() => q(".ix"));
    await sleep(600);
    if (n === "img-svg-src") {
      click(".ix .seg button", "源码");
      await sleep(900);
    }
    return true;
  }
  if (n === "img-hist" || n === "img-cmp") {
    ex.setImg({ mode: "slide", bg: "check", align: "c", zoom: "fit" });
    await router.replace("/history");
    await waitFor(() => q(".h2-lg"));
    if (n === "img-hist") {
      hs.days = 0;
      hs.selected = 4796;
      hs.file = fx.F_LOGO;
      await waitFor(() => q(".ix"), 5000);
    } else {
      cmp.open({ rev: 4380, author: "高远", date: "" }, { rev: 4821, author: "林致远", date: "" }, { target: "assets/brand" });
      await waitFor(() => q(".ix"), 5000);
    }
    await sleep(700);
    return true;
  }
  if (n === "img-rb" || n === "img-rb-cmp") {
    ex.setImg({ mode: "slide", bg: "check", align: "c", zoom: "fit" });
    await repo.loadBookmarks();
    await router.replace("/repo");
    await waitFor(() => q(".ws-bar"));
    await repo.openBookmark(RB_ROOT, { dir: "trunk/assets/brand" });
    await waitFor(() => repo.dirs[repo.dir]?.phase === "ready");
    repo.select("trunk/assets/brand/settle-logo.png");
    await waitFor(() => repo.targetDetail.cat);
    await sleep(500);
    if (n === "img-rb-cmp") {
      repo.setWide("img");
      await waitFor(() => q(".ix"));
      await sleep(700);
    }
    return true;
  }

  // ---- timeline ----
  if (n.startsWith("tl-")) {
    await wc.refresh(path);
    const specs: Record<string, LaneSpec[]> = {
      "tl-entry": [], "tl-one": [wcSpec(fx.F_FEE)], "tl-hover": [wcSpec(fx.F_FEE)], "tl-move": [wcSpec(fx.F_FEE)], "tl-local": [wcSpec(fx.F_FEE)], "tl-add": [wcSpec(fx.F_FEE)],
      "tl-multi": [wcSpec(fx.F_FEE), urlSpec(REL), wcSpec("src/modules/settlement/batch/OldBatchTaskRunner.java")],
      "tl-branch": [wcSpec(fx.F_FEE), urlSpec(REL), wcSpec("src/modules/settlement/batch/OldBatchTaskRunner.java")],
      "tl-del": [wcSpec(fx.F_FEE), urlSpec(REL), wcSpec("src/modules/settlement/batch/OldBatchTaskRunner.java")],
      "tl-author": [wcSpec(fx.F_FEE), urlSpec(REL), wcSpec("src/modules/settlement/batch/OldBatchTaskRunner.java")],
      "tl-30": [wcSpec(fx.F_FEE), urlSpec(REL), wcSpec("src/modules/settlement/batch/OldBatchTaskRunner.java")],
      "tl-pick": [wcSpec(fx.F_FEE)], "tl-dir": [wcSpec("src/modules/settlement/fee")], "tl-dense": [wcSpec("pom.xml"), wcSpec(fx.F_FEE)], "tl-legend": [wcSpec(fx.F_FEE)], "tl-loading": [wcSpec(fx.F_FEE)],
    };
    tls.setSpecs(path, specs[n] ?? [wcSpec(fx.F_FEE)]);
    await router.replace("/history");
    await waitFor(() => q(".h2-lg"));
    if (n === "tl-entry") return true;
    hs.enterTimeline();
    tls.on = true;
    if (n === "tl-30") hs.days = 30;
    if (n === "tl-author") hs.author = "许嘉宁";
    await waitFor(() => q(".tl-pt"), 5000);
    await sleep(900);
    const pt = (rev: string) => [...document.querySelectorAll<HTMLElement>(".tl-pt")].find((e) => e.getAttribute("aria-label")?.startsWith(rev));
    if (n === "tl-hover") pt("r4790")?.dispatchEvent(new MouseEvent("mouseenter", { bubbles: false }));
    if (n === "tl-move") pt("r4790")?.click();
    if (n === "tl-local") pt("本地改动")?.click();
    if (n === "tl-add") click(".tl-add");
    if (n === "tl-branch" || n === "tl-author") pt("r4806")?.click();
    if (n === "tl-del") pt("r4822")?.click();
    if (n === "tl-dense") click(".tl-lab .n", "pom");
    if (n === "tl-legend") click(".tl-legend-btn");
    if (n === "tl-pick") {
      pt("r4612")?.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
      pt("r4821")?.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
    }
    if (n === "tl-dir") {
      click(".tl-tw");
      await sleep(900);
    }
    await sleep(500);
    return true;
  }

  // ---- command log ----
  if (n.startsWith("log-") && n !== "log-err" && n !== "log-set" && n !== "log-clear") {
    log.reset();
    log.selected = { "log-list": 10, "log-ok": 4, "log-mask": 9, "log-url": 5, "log-bin": 12, "log-run": 14, "log-slow": 11, "log-search": 10, "log-note": 11, "log-wc": 6 }[n] ?? 10;
    if (n === "log-slow") log.result = "slow";
    if (n === "log-search") log.query = "E170013";
    if (n === "log-wc") log.wc = fx.exWc(1);
    await router.replace("/log");
    await waitFor(() => q(".cl-r") || q(".cl-empty"));
    await sleep(700);
    if (n === "log-note") {
      click(".cl-note.add");
      await sleep(200);
      const t = q<HTMLTextAreaElement>(".cl-note.edit textarea");
      if (t) {
        t.value = "时间线第一次读这个文件要 12 秒，之后走本地缓存就快了";
        t.dispatchEvent(new Event("input", { bubbles: true }));
      }
    }
    if (n === "log-export") click(".h2-bar .btn", "导出");
    await sleep(400);
    return true;
  }
  if (n === "log-err") {
    await router.replace("/workspace");
    await waitFor(() => q(".raw-lk"), 5000);
    await sleep(500);
    return true;
  }
  if (n === "log-set" || n === "log-clear") {
    await router.replace({ path: "/settings", query: { section: "log" } });
    await waitFor(() => q("#st-log"));
    await sleep(700);
    if (n === "log-clear") {
      click("#st-log .btn", "清空全部记录");
      await sleep(400);
    }
    return true;
  }

  // ---- terminal ----
  if (n === "term-set") {
    await router.replace({ path: "/settings", query: { section: "terminal" } });
    await waitFor(() => q("#st-terminal .st-btn-pick"));
    await sleep(600);
    click("#st-terminal .st-btn-pick");
    return true;
  }
  if (n.startsWith("term-")) {
    await toWork(n === "term-file" ? fx.F_FEE : undefined);
    if (n === "term-wc") ctx(q(".wc.cur .wc-row"), 120, 30);
    if (n === "term-more") click('.ws-bar [title="更多"]');
    if (n === "term-file") ctx(toRow(fx.F_FEE), 160, 14);
    if (n === "term-done") await ex.openInTerminal(`${path}/src/modules/settlement/fee`, path);
    if (n === "term-miss") {
      await sleep(300);
      await ex.openInTerminal(`${path}/src/modules/settlement/fee`, path);
    }
    await sleep(500);
    return true;
  }

  // ---- quick look ----
  if (n === "ql-mac-repo") {
    await repo.loadBookmarks();
    await router.replace("/repo");
    await waitFor(() => q(".ws-bar"));
    await repo.openBookmark(RB_ROOT, { dir: "trunk/assets/templates" });
    await waitFor(() => repo.dirs[repo.dir]?.phase === "ready");
    repo.select("trunk/assets/templates/结算单模板.xlsx");
    await sleep(500);
    key(q(".rb-scroll") ?? document.body, " ");
    await sleep(600);
    return true;
  }
  if (n.startsWith("ql")) {
    const file = { "qlw-text": fx.F_FEE, "qlw-img": fx.F_LOGO, "qlw-pdf": fx.F_PDF, "qlw-none": fx.F_PSD, "qlw-menu": fx.F_HEADER, "ql-mac": fx.F_LOGO }[n] ?? fx.F_LOGO;
    await toWork(file);
    if (n === "qlw-menu") ctx(toRow(file), 160, 14);
    else {
      key(q(".ws-scroll"), " ");
      await sleep(900);
    }
    return true;
  }
  return false;
}
