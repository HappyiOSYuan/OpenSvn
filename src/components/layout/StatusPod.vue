<script setup lang="ts">
import {
  ArrowDownToLine,
  ChevronUp,
  Pin,
  CircleAlert,
  CircleCheck,
  GitCompare,
  History,
  Info,
  RefreshCw,
  ScanSearch,
  TriangleAlert,
  Undo2,
  Upload,
  X,
} from "lucide-vue-next";
import { computed, onBeforeUnmount, ref, watch, watchEffect } from "vue";
import "../../styles/aftercommit.css";
import "../../styles/preflight.css";
import { useRoute, useRouter } from "vue-router";
import { useBranchStore } from "../../stores/branch";
import { LEVEL, usePodStore, type PodButton, type PodEntry } from "../../stores/pod";
import { useAccessStore } from "../../stores/access";
import { useTmStore } from "../../stores/timemachine";
import { useUptoStore } from "../../stores/upto";
import { useUpfStore } from "../../stores/upf";
import { useCommitStore } from "../../stores/commit";
import { useRepoStore } from "../../stores/repo";
import { useServerStore } from "../../stores/server";
import CopyBtn from "../server/CopyBtn.vue";
import { Play } from "lucide-vue-next";
import { useUiStore } from "../../stores/ui";
import { useWcStore } from "../../stores/wc";
import { useWorkspaceStore } from "../../stores/workspace";
import { useUpdatePod } from "../../composables/useUpdatePod";
import { useVerifyPod } from "../../composables/useVerifyPod";
import { useDumpPod } from "../../composables/useDumpPod";
import { svnCancel } from "../../api/svn";
import { useTransferStore, isActive } from "../../stores/transfer";
import TransferPod from "../transfer/TransferPod.vue";
import { podForm, podTall } from "../transfer/podForm";
import "../../styles/transfer.css";
import { clauses, t } from "../../i18n";
import { categoryOf, checkoutPodName, incomingTitle, isCommitable } from "../../utils/wc";

/**
 * 状态舱（handoff 3.2）：画布底部居中、距底 14px 的反色玻璃药丸。
 * 有条目时按优先级显示最高的一条（pod store）；没有条目时按页面画空闲形态：
 * 工作区 / 历史 = 空闲展开（工作区 6 秒后收成安静）、提交 = 将提交 N 个文件、冲突 = 冲突数。
 * 设置、欢迎、向导页不显示空闲形态。
 */
const pod = usePodStore();
useUpdatePod();
useVerifyPod();
useDumpPod();
const br = useBranchStore();
const ws = useWorkspaceStore();
const wc = useWcStore();
const ui = useUiStore();
const cs = useCommitStore();
const tm = useTmStore();
const upto = useUptoStore();
const upf = useUpfStore();
const route = useRoute();
const router = useRouter();
const sv = useServerStore();
const repoStore = useRepoStore();
const access = useAccessStore();
const tf = useTransferStore();

// ---- 工作副本格式不对：状态舱安静地写一行，没有更新、提交按钮 ----
const fmtPods = computed(() =>
  ws.list.map((w): [string, string] => {
    const i = access.issueOf(w.path);
    const up = access.upgradeOf(w.path);
    const quiet = !i || up?.phase === "running" || up?.phase === "done";
    return [w.path, quiet ? "" : `${i.kind === "new" ? "new" : "old"}:${i.format ?? "?"}`];
  }),
);
/** What each working copy's format line says now (kind:format), so the line is only put in again when that changes. */
const fmtShown = new Map<string, string>();
watch(
  fmtPods,
  (list) => {
    for (const [p, sig] of list) {
      const id = `fmt:${p}`;
      if (!sig) {
        pod.clear(id);
        fmtShown.delete(p);
      } else if (fmtShown.get(p) !== sig || !pod.entries.some((e) => e.id === id)) {
        fmtShown.set(p, sig);
        const kind = sig.slice(0, sig.indexOf(":"));
        const format = sig.slice(sig.indexOf(":") + 1);
        pod.add(LEVEL.attention, "info", { id, wcPath: p, title: kind === "new" ? () => t("格式 {format}，本机 svn 打不开", { format }) : () => t("格式 {format}，升级后才能用", { format }) });
      }
    }
  },
  { immediate: true, deep: true },
);

// ---- 页面与工作副本同步给 store ----
const page = computed(() => {
  switch (String(route.name)) {
    case "workspace":
    case "commit":
    case "history":
    case "conflict":
      return String(route.name) as "workspace" | "commit" | "history" | "conflict";
    case "server":
    case "server-repo":
      return "server" as const;
    case "repo":
      return "repo" as const;
    default:
      return "hidden" as const;
  }
});
watchEffect(() => {
  pod.page = page.value;
  pod.wcPath = ws.currentPath;
});

// ---- 把已有的进行中任务接进来：更新、检出 ----
watch(
  () => wc.updating,
  (u, prev) => {
    if (u) {
      const head = u.target ?? wc.snap(u.path)?.incoming?.head;
      pod.task({
        id: `update:${u.path}`,
        wcPath: u.path,
        title: head ? () => t("正在更新到 r{rev}", { rev: head }) : () => t("正在更新"),
        sub: u.filesDone ? () => t("已更新 {n} 个文件", { n: u.filesDone }) : undefined,
        sideText: head ? () => t("正在更新到 r{rev}", { rev: head }) : () => t("正在更新…"),
      });
    } else if (prev) pod.clear(`update:${prev.path}`);
  },
  { deep: true },
);
watch(
  () => wc.updateResult,
  (r) => {
    if (!r || r.closed) return;
    const n = r.result.conflicts.length;
    const snapId = r.result.snapshot_id;
    const xs = tf.latestOf(r.path);
    const detail = xs && xs.rows.length ? { label: () => t("详情"), kind: "link" as const, run: () => tf.openPanel(xs.id) } : null;
    if (r.kind === "upto" && !n) {
      void upto.refreshPinned(r.path);
      if (tm.offerUpdateUndo(r.path, r.result, () => t("工作副本停在这个版本"), detail?.run)) return;
      pod.result({ id: `update-result:${r.path}`, wcPath: r.path, tone: "ok", ttl: 10000, title: () => t("已更新到 r{rev}", { rev: r.result.revision }), sub: () => t("工作副本停在这个版本"), buttons: [...(detail ? [detail] : [])] });
      return;
    }
    if (r.kind === "choices" && r.choices) {
      void upto.refreshPinned(r.path);
      const run = upf.finish(r.path, r.choices);
      const keptLocal = r.choices.kept_local.length;
      const tookServer = r.choices.took_server.length;
      const parts: (() => string)[] = [];
      if (keptLocal) parts.push(() => t("以本地为准 {n} 个", { n: keptLocal }));
      if (tookServer) parts.push(() => t("以服务器为准 {n} 个", { n: tookServer }));
      const sum = parts.length ? () => clauses(parts.map((part) => part())) : undefined;
      const view = { label: () => t("查看结果"), kind: "link" as const, run: () => upf.openResult(r.path) };
      if (n) {
        pod.result({ id: `update-result:${r.path}`, wcPath: r.path, tone: "warn", persistent: true, title: () => t("已更新到 r{rev}，还有 {n} 个冲突", { rev: r.result.revision, n }), sub: sum, buttons: [...(run ? [view] : []), ...(detail ? [detail] : []), { label: () => t("去解决"), kind: "primary" as const, run: () => void router.push("/conflict") }] });
      } else if (snapId) {
        pod.undo({
          id: `update-result:${r.path}`,
          wcPath: r.path,
          title: () => t("已更新到 r{rev}", { rev: r.result.revision }),
          sub: sum ?? (() => t("没有冲突")),
          label: () => t("撤销更新"),
          viewLabel: run ? () => t("查看结果") : undefined,
          onUndo: () => void tm.openDrawer({ snapId, step: "undo" }),
          onView: () => (run ? upf.openResult(r.path) : void tm.openDrawer({ snapId })),
          onDetail: detail ? detail.run : undefined,
        });
      } else pod.result({ id: `update-result:${r.path}`, wcPath: r.path, tone: "ok", ttl: 6000, title: () => t("已更新到 r{rev}", { rev: r.result.revision }), sub: sum ?? (() => t("没有冲突")), buttons: [...(run ? [view] : []), ...(detail ? [detail] : [])] });
      return;
    }
    if (r.kind === "latest") {
      void upto.refreshPinned(r.path);
      pod.result({ id: `update-result:${r.path}`, wcPath: r.path, tone: n ? "warn" : "ok", persistent: n > 0, ttl: 4000, title: n ? () => t("已回到最新，r{rev}，{n} 个文件有冲突", { rev: r.result.revision, n }) : () => t("已回到最新，r{rev}", { rev: r.result.revision }), sub: n ? undefined : () => t("没有冲突"), buttons: n ? [...(detail ? [detail] : []), { label: () => t("去解决"), kind: "primary" as const, run: () => void router.push("/conflict") }] : [...(detail ? [detail] : [])] });
      return;
    }
    void upto.refreshPinned(r.path);
    // 更新前有本地改动存了快照：状态舱进入撤销形态（撤销更新 + 查看快照）；有冲突时先解决冲突才能撤销
    if (!n && tm.offerUpdateUndo(r.path, r.result, undefined, detail?.run)) return;
    pod.result({
      id: `update-result:${r.path}`,
      wcPath: r.path,
      tone: n ? "warn" : "ok",
      persistent: n > 0,
      title: n ? () => t("已更新到 r{rev}，{n} 个文件有冲突", { rev: r.result.revision, n }) : () => t("已更新到 r{rev}", { rev: r.result.revision }),
      sub: n ? (snapId ? () => t("更新前的本地改动已存快照") : undefined) : () => t("{n} 个文件", { n: r.result.changed }),
      buttons: n
        ? [
            ...(snapId ? [{ label: () => t("在时光机里看"), kind: "link" as const, run: () => void tm.openDrawer({ snapId }) }] : []),
            ...(detail ? [detail] : []),
            { label: () => t("去解决"), kind: "primary" as const, run: () => void router.push("/conflict") },
          ]
        : [...(detail ? [detail] : [])],
    });
  },
);
// 切到别的视图：撤销浮条消失（快照留在时光机里）
watch(
  () => route.name,
  () => pod.endUndo(),
);
watch(
  () => [ui.checkout.phase, ui.checkout.filesDone, ui.checkout.currentFile] as const,
  ([phase, done, file]) => {
    const id = "checkout";
    if (phase === "running" || phase === "cancelling") {
      const cancelling = phase === "cancelling";
      const podName = checkoutPodName(ui.checkout.url, ui.checkout.dest);
      const live = tf.latestOf(null);
      const xid = live && live.op === "checkout" && isActive(live) ? live.id : tf.begin({ op: "checkout", wcPath: null, podId: id });
      const xs = tf.get(xid);
      if (xs && cancelling) xs.cancelling = true;
      if (xs && file) xs.curPath = file;
      pod.task({
        id,
        wcPath: null,
        title: cancelling ? () => t("正在取消检出") : () => t("正在检出 {name}", { name: podName }),
        sub: cancelling ? () => t("等 svn 结束当前文件") : file || (() => t("已下载 {n} 个文件", { n: done })),
        sideText: cancelling ? () => t("正在取消…") : () => t("正在检出…"),
        buttons: cancelling ? [] : [{ label: () => t("取消"), kind: "secondary", run: () => void cancelCheckout() }],
      });
    } else {
      pod.clear(id);
      const live = tf.latestOf(null);
      if (live && live.op === "checkout" && isActive(live)) {
        tf.finish(live.id);
        tf.dismiss(live.id);
      }
    }
  },
);
async function cancelCheckout() {
  if (ui.checkout.phase !== "running") return;
  ui.checkout.phase = "cancelling";
  try {
    await svnCancel("checkout");
  } catch {
    /* the checkout promise settles on its own */
  }
}

// ---- 空闲形态要用的数据 ----
const cur = computed(() => ws.current);
const branchShort = computed(() => (cur.value?.branch ?? "").split("/").pop() ?? "");
const rev = computed(() => (ws.currentPath ? wc.snap(ws.currentPath)?.revision ?? cur.value?.revision ?? null : null));
const incoming = computed(() => (ws.currentPath ? wc.snap(ws.currentPath)?.incoming?.count ?? ws.currentMeta?.incoming ?? 0 : 0));
const incomingFiles = computed(() => (ws.currentPath ? wc.snap(ws.currentPath)?.incoming?.files ?? ws.currentMeta?.incomingFiles : undefined));
const incomingBadge = computed(() => incomingFiles.value || incoming.value);
const incomingText = computed(() => incomingTitle(incoming.value, incomingFiles.value));
/** 服务器改了、你本地也改过的文件数（随新版本检查一起算；没有新版本时为 0）。 */
const bothN = computed(() => (incoming.value ? upf.bothOf(ws.currentPath) : 0));
const commitN = computed(() => (ws.currentPath ? wc.commitableCount(ws.currentPath) : 0));
const commitSummary = computed(() => {
  const path = ws.currentPath;
  const snap = path ? wc.snap(path) : null;
  if (!snap || !path) return "";
  const off = new Set(cs.unchecked[path] ?? []);
  let mod = 0;
  let add = 0;
  let n = 0;
  for (const s of snap.items) {
    if (!isCommitable(categoryOf(s)) || off.has(s.path)) continue;
    n++;
    if (s.status_code === "added") add++;
    else mod++;
  }
  const parts: string[] = [];
  if (mod) parts.push(t("修改 {n}", { n: mod }));
  if (add) parts.push(t("新增 {n}", { n: add }));
  return n ? t("{summary}，提交到 {branch}", { summary: clauses(parts), branch: branchShort.value || t("当前分支") }) : "";
});
/** False until the first status of the current working copy is in: the commit page then says it is reading instead of "no files". */
const commitReady = computed(() => !!(ws.currentPath && wc.snap(ws.currentPath)));
const commitCount = computed(() => {
  const path = ws.currentPath;
  const snap = path ? wc.snap(path) : null;
  if (!snap || !path) return 0;
  const off = new Set(cs.unchecked[path] ?? []);
  return snap.items.filter((s) => isCommitable(categoryOf(s)) && !off.has(s.path)).length;
});

const entry = computed<PodEntry | null>(() => pod.current);
// 传输（提交 / 更新 / 检出）进行中和没成的结果用自己的形态；更高优先级的页面状态（过去时、冲突、提交前检查）仍然盖在上面。
const xf = computed(() => {
  void tf.tick;
  const x = tf.podSession(ws.currentPath);
  if (!x) return null;
  const c = pod.current;
  if (isActive(x)) return c && c.id === x.podId ? x : null;
  return !c || c.level >= LEVEL.attention ? x : null;
});
const xfForm = computed(() => (xf.value ? podForm(xf.value, tf.panelId === xf.value.id, page.value === "commit") : null));
// 冲突页的空闲形态是「冲突进度」，由冲突视图（后续任务）通过 pod.conflict() 提供；没有进度时不画。
// 提交页的空闲形态等 CommitView 改版（route.meta.legacy === false）后再出：现在的提交页底栏自己写着「将提交 N 个文件」，叠上去会盖住它。
const idlePages = computed(() => (page.value === "commit" ? route.meta.legacy === false : page.value === "workspace" || page.value === "history"));
// 服务端页：svnserve 停止时给「启动」，仓库页给地址和复制；其余时候不画空闲形态
const srvIdle = computed<"stopped" | "addr" | null>(() => {
  if (page.value !== "server" || !sv.loaded) return null;
  // 远程节点：svnserve 由服务器管，不给启动；连上了才给地址
  if (sv.isRemote) return route.name === "server-repo" && sv.repoUrls && sv.nodeConn === "ok" ? "addr" : null;
  if (sv.localState === "stopped") return "stopped";
  if (route.name === "server-repo" && sv.repoUrls && (sv.localState === "running" || sv.localState === "external")) return "addr";
  return null;
});
const srvAddr = computed(() => sv.repoUrls?.lan[0] ?? sv.repoUrls?.local ?? "");
const srvAddrParts = computed(() => {
  const i = srvAddr.value.lastIndexOf("/");
  return [srvAddr.value.slice(0, i), srvAddr.value.slice(i + 1)];
});
const repoIdle = computed(() => page.value === "repo" && repoStore.current !== null && !repoStore.wide);
const shown = computed(() => xf.value !== null || entry.value !== null || (idlePages.value && cur.value !== null) || srvIdle.value !== null || repoIdle.value);
const quietForm = computed(() => !entry.value && !xf.value && page.value === "workspace" && pod.quiet);
/** Which content block is on: a change of key crossfades; the same key updates in place. */
const key = computed(() => {
  if (xf.value) return `xf:${xf.value.id}:${xfForm.value}`;
  if (entry.value) return `e:${entry.value.id}:${entry.value.line2 ? "2" : "1"}`;
  if (quietForm.value) return "quiet";
  if (srvIdle.value) return `idle:srv:${srvIdle.value}:${srvAddr.value}`;
  if (repoIdle.value) return `idle:repo:${repoStore.currentId}:${repoStore.dir}:${repoStore.rev}`;
  return `idle:${page.value}`;
});

const ICON: Record<string, unknown> = {
  ok: CircleCheck,
  warn: TriangleAlert,
  err: CircleAlert,
  info: Info,
  spin: RefreshCw,
  past: History,
  scan: ScanSearch,
};
const iconOf = (e: PodEntry) => e.icon ?? ICON[e.tone];
const btnClass = (b: PodButton) => (b.kind === "primary" ? "pp" : b.kind === "link" ? "lk" : "pg");
const assertive = computed(() => entry.value?.tone === "err" || xfForm.value === "fail");

// ---- 撤销 ----
const RING = 81.7;
const undoOffset = computed(() => {
  const u = entry.value?.undo;
  return u ? RING * (1 - u.remaining / u.total) : 0;
});
const undoSeconds = computed(() => Math.ceil((entry.value?.undo?.remaining ?? 0) / 1000));
function doUndo() {
  const e = entry.value;
  if (!e?.undo) return;
  const run = e.undo.onUndo;
  pod.clear(e.id);
  run();
}

// ---- 空闲动作 ----
function goUpdate() {
  void upto.updateLatest();
}
// 更新旁边的 ▾：更新到最新 / 更新到指定版本…（向上弹出）
const pinnedRev = computed(() => upto.pinnedCur);
const headRev = computed(() => (ws.currentPath ? wc.snap(ws.currentPath)?.incoming?.head ?? null : null));
const upMenu = ref<{ x: number; y: number } | null>(null);
function toggleUpMenu(e: MouseEvent) {
  if (upMenu.value) {
    upMenu.value = null;
    return;
  }
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  upMenu.value = { x: Math.max(8, Math.min(r.right - 270, window.innerWidth - 278)), y: window.innerHeight - r.top + 8 };
  document.addEventListener("mousedown", closeUpMenu, true);
  document.addEventListener("keydown", onUpMenuKey, true);
}
function closeUpMenu(e?: Event) {
  if (e && (e.target as HTMLElement).closest?.(".pod-up-menu, .sb-c")) return;
  upMenu.value = null;
  document.removeEventListener("mousedown", closeUpMenu, true);
  document.removeEventListener("keydown", onUpMenuKey, true);
}
function onUpMenuKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.stopPropagation();
    closeUpMenu();
  }
}
onBeforeUnmount(() => closeUpMenu());
function pickUp(kind: "latest" | "rev" | "check") {
  closeUpMenu();
  if (kind === "latest") void upto.updateLatest();
  else if (kind === "check") void upto.updateLatest({ manual: true });
  else void upto.openDialog();
}
const pinTip = computed(() =>
  upto.behind ? t("工作副本停在 r{rev}，服务器上之后的 {n} 个提交不会自动拿下来", { rev: pinnedRev.value ?? "", n: upto.behind }) : t("工作副本停在 r{rev}，服务器上之后的提交不会自动拿下来", { rev: pinnedRev.value ?? "" }),
);
const go = (p: string) => void router.push(p);

// ---- 尺寸：舱体宽高跟着当前内容走（弹簧过渡），内容交接时新旧 crossfade ----
const w = ref(0);
const h = ref(44);
let ro: ResizeObserver | null = null;
let tracked: HTMLElement | null = null;
function measure() {
  if (!tracked) return;
  w.value = tracked.offsetWidth;
  h.value = tracked.offsetHeight;
}
function track(el: Element) {
  tracked = el as HTMLElement;
  ro?.disconnect();
  if (typeof ResizeObserver !== "undefined") {
    ro = new ResizeObserver(measure);
    ro.observe(tracked);
  }
  measure();
}
onBeforeUnmount(() => ro?.disconnect());

function onFocusOut(e: FocusEvent) {
  const root = e.currentTarget as HTMLElement;
  if (!root.contains(e.relatedTarget as Node | null)) pod.setFocus(false);
}
function onEsc() {
  const e = entry.value;
  if (e?.undo) pod.clear(e.id);
}
const inset = computed(() => (page.value === "repo" ? (repoStore.wide ? "inset-repo-wide" : "inset-repo") : pod.drawerOpen && page.value === "workspace" ? "inset-drawer" : page.value === "commit" ? "inset-commit" : ""));
</script>

<template>
  <Transition name="podw">
    <div v-if="shown" :class="['pod-wrap', inset]">
      <div
        :class="['pod', { q: quietForm, 'xf-tall': xf && xfForm && podTall(xfForm) }]"
        :style="{ width: w + 'px', height: h + 'px' }"
        role="status"
        :aria-live="assertive ? 'assertive' : 'polite'"
        tabindex="0"
        @keydown.esc="onEsc"
        @pointerenter="pod.setHover(true)"
        @pointerleave="pod.setHover(false)"
        @focusin="pod.setFocus(true)"
        @focusout="onFocusOut"
      >
        <Transition name="podc" appear @enter="track">
          <!-- 传输：上传 / 更新 / 检出的进度，确认，没成的结果 -->
          <TransferPod v-if="xf && xfForm" :key="key" :session="xf" :form="xfForm" />
          <!-- 有条目：消息 / 进行中 / 撤销 / 两行 -->
          <div v-else-if="entry" :key="key" :class="['pod-in']">
            <template v-if="entry.undo">
              <span class="pi ok"><CircleCheck /></span>
              <span class="pt" style="max-width: 400px">{{ entry.title }}</span>
              <span v-if="entry.sub" class="ps">{{ entry.sub }}</span>
              <span class="sep" />
              <button type="button" class="btn pp undo" :aria-label="t('{action}，剩余 {n} 秒', { action: entry.undo.label ?? t('撤销'), n: undoSeconds })" @click="doUndo">
                <span class="ringbox">
                  <Undo2 class="ic" />
                  <svg class="ring" viewBox="0 0 30 30" aria-hidden="true">
                    <circle cx="15" cy="15" r="13" class="rb" />
                    <circle class="rc" cx="15" cy="15" r="13" :stroke-dasharray="RING" :stroke-dashoffset="undoOffset" />
                  </svg>
                </span>{{ entry.undo.label ?? t("撤销") }}
              </button>
              <button v-if="entry.undo.onView" type="button" class="btn lk" @click="entry.undo.onView?.()">{{ entry.undo.viewLabel ?? t("在时光机里看") }}</button>
              <button v-if="entry.undo.onDetail" type="button" class="btn lk" @click="entry.undo.onDetail?.()">{{ t("详情") }}</button>
              <button type="button" class="btn ic" :aria-label="t('关闭')" @click="pod.clear(entry.id)"><X /></button>
            </template>
            <template v-else>
              <span :class="['pi', entry.tone]">
                <component :is="iconOf(entry)" v-if="entry.tone !== 'dot'" :class="['ic', { spin: entry.tone === 'spin' }]" />
                <span v-else class="wcdot" />
              </span>
              <span v-if="entry.line2" class="pstack">
                <span class="pt" style="max-width: 440px">{{ entry.title }}</span>
                <span class="ps" style="max-width: 440px">{{ entry.line2 }}</span>
              </span>
              <template v-else>
                <span class="pt" style="max-width: 440px">{{ entry.title }}</span>
                <span v-if="entry.sub" class="ps" style="max-width: 320px">{{ entry.sub }}</span>
              </template>
              <template v-if="entry.buttons.length">
                <span class="sep" />
                <button v-for="(b, i) in entry.buttons" :key="i" type="button" :class="['btn', btnClass(b)]" :disabled="b.disabled" @click="b.run()">
                  <component :is="b.icon" v-if="b.icon" class="ic" />{{ b.label }}
                </button>
              </template>
              <span v-else style="width: 8px" />
              <button v-if="entry.closable" type="button" class="btn ic" :aria-label="t('关闭')" @click="pod.clear(entry.id)"><X /></button>
              <div v-if="entry.progress !== undefined" :class="['prog', { ind: entry.progress === null }]">
                <i :style="entry.progress !== null ? { width: Math.max(0, entry.progress) + '%' } : undefined" />
              </div>
            </template>
          </div>

          <!-- 空闲：安静 -->
          <div v-else-if="quietForm" :key="key" class="pod-in q">
            <span class="wcdot" />
            <button type="button" :class="['pt mono br-lk', { 'open-pop': br.menu.open }]" data-br-chip aria-haspopup="menu" :aria-expanded="br.menu.open" :title="t('切换分支或标签（⌘B）')" @click.stop="br.openMenu($event.currentTarget as Element)">{{ branchShort }}</button><span v-if="rev" class="pt mono">r{{ rev }}</span>
            <span v-if="pinnedRev" class="qn pin" :title="pinTip"><Pin class="ic" /></span>
            <span v-else-if="incoming" class="qn" :title="incomingText"><ArrowDownToLine class="ic" />{{ incomingBadge }}</span>
            <button v-if="bothN && !pinnedRev" type="button" class="qn upf-qn" :title="t('其中 {n} 个文件你也改过', { n: bothN })" @click="pickUp('check')"><GitCompare class="ic" />{{ bothN }}</button>
          </div>

          <!-- 空闲：服务端 -->
          <div v-else-if="srvIdle === 'stopped'" :key="key" class="pod-in">
            <i class="live off" /><span class="pt">{{ t("svnserve 已停止") }}</span><span class="ps">{{ t("别人现在连不上") }}</span>
            <span class="sep" />
            <button type="button" class="btn pp" :disabled="sv.starting" @click="sv.start()"><Play class="ic" />{{ t("启动") }}</button>
          </div>
          <div v-else-if="srvIdle === 'addr'" :key="key" class="pod-in">
            <i class="live" /><span class="addr-p">{{ srvAddrParts[0] }}<i>/</i>{{ srvAddrParts[1] }}</span>
            <span class="sep" />
            <CopyBtn :text="srvAddr" :label="t('复制地址')" class="pg" />
          </div>

          <!-- 空闲：仓库页 = 书签名、当前层，和「检出」 -->
          <div v-else-if="repoIdle && repoStore.current" :key="key" class="pod-in">
            <span class="wcdot" />
            <span class="pt mono">{{ repoStore.dir ? repoStore.dir.split("/").slice(-2).join("/") : "/" }}</span><span v-if="repoStore.head" class="pt mono">r{{ repoStore.rev ?? repoStore.head }}</span>
            <span class="sep" />
            <button type="button" class="btn lk" @click="repoStore.openCheckout()">{{ t("检出 {name}…", { name: (repoStore.dir ? repoStore.dir.split("/").pop() : repoStore.nameOfBm(repoStore.current)) ?? "" }) }}</button>
          </div>

          <!-- 空闲：提交页 = 将提交 N 个文件 -->
          <div v-else-if="page === 'commit'" :key="key" class="pod-in">
            <span class="wcdot" />
            <span class="pt">{{ !commitReady ? t("正在读取改动") : commitCount ? t("将提交 {n} 个文件", { n: commitCount }) : t("没有可提交的文件") }}</span>
            <span v-if="commitSummary" class="ps">{{ commitSummary }}</span>
            <span v-else style="width: 8px" />
          </div>

          <!-- 空闲：展开（工作区、历史） -->
          <div v-else :key="key" class="pod-in">
            <span class="wcdot" />
            <button type="button" :class="['pt mono br-lk', { 'open-pop': br.menu.open }]" data-br-chip aria-haspopup="menu" :aria-expanded="br.menu.open" :title="t('切换分支或标签（⌘B）')" @click.stop="br.openMenu($event.currentTarget as Element)">{{ branchShort }}</button><span v-if="rev" class="pt mono">r{{ rev }}</span>
            <span class="sep" />
            <span v-if="pinnedRev" class="pin-chip" :title="pinTip"><Pin class="ic" />{{ t("停在 r{rev}", { rev: pinnedRev }) }}</span>
            <template v-else-if="incoming">
              <button type="button" class="btn lk shrink" :title="incomingText" @click="go('/history')">{{ incomingText }}</button>
              <button v-if="bothN" type="button" class="btn lk upf-hint" :title="t('其中 {n} 个文件你也改过，点一下先看看', { n: bothN })" @click="pickUp('check')"><GitCompare class="ic" /><span class="full">{{ t("其中 {n} 个文件你也改过", { n: bothN }) }}</span><span class="short">{{ bothN }}</span></button>
            </template>
            <span v-else class="ps" style="padding-right: 6px">{{ t("已是最新") }}</span>
            <button v-if="pinnedRev" type="button" class="btn pg" :disabled="wc.isBusy" @click="upto.backToLatest()"><ArrowDownToLine class="ic" />{{ t("回到最新") }}</button>
            <span v-else class="splitb">
              <button type="button" class="btn pg" :disabled="wc.isBusy" @click="goUpdate"><ArrowDownToLine class="ic" />{{ t("更新") }}</button>
              <button type="button" class="btn pg sb-c" :disabled="wc.isBusy" :aria-label="t('更多更新方式')" aria-haspopup="menu" :aria-expanded="!!upMenu" :title="t('更多更新方式')" @click.stop="toggleUpMenu"><ChevronUp class="ic" /></button>
            </span>
            <button type="button" class="btn pp" :disabled="!commitN" @click="go('/commit')"><Upload class="ic" />{{ t("提交") }}{{ commitN ? ` ${commitN}` : "" }}</button>
          </div>
        </Transition>
      </div>
    </div>
  </Transition>
  <Teleport to="body">
    <Transition name="pop">
      <div v-if="upMenu" class="menu-pop pod-up-menu" role="menu" :aria-label="t('更多更新方式')" :style="{ left: upMenu.x + 'px', bottom: upMenu.y + 'px' }">
        <button type="button" class="side-menu-item" role="menuitem" @click="pickUp('latest')">
          <ArrowDownToLine class="ic" /><span class="m-t">{{ t("更新到最新") }}<span class="m-s">{{ headRev && incoming ? `r${rev} → r${headRev}` : t("已是最新，r{rev}", { rev: rev ?? "" }) }}</span></span>
        </button>
        <button type="button" class="side-menu-item" role="menuitem" @click="pickUp('check')">
          <GitCompare class="ic" /><span class="m-t">{{ t("先看看会和哪些文件冲突…") }}<span class="m-s">{{ bothN ? t("{n} 个文件两边都改了", { n: bothN }) : t("服务器的新版本和你的改动对照一下") }}</span></span>
        </button>
        <button type="button" class="side-menu-item" role="menuitem" @click="pickUp('rev')">
          <Pin class="ic" /><span class="m-t">{{ t("更新到指定版本…") }}<span class="m-s">{{ t("回到以前的某个版本，本地改动会保留") }}</span></span>
        </button>
      </div>
    </Transition>
  </Teleport>
</template>

<style>
.podw-enter-active { transition: opacity 200ms var(--e-out), transform 200ms var(--e-out); }
.podw-leave-active { transition: opacity 160ms var(--e-exit), transform 160ms var(--e-exit); }
.podw-enter-from, .podw-leave-to { opacity: 0; transform: translateY(8px); }
html.rm .podw-enter-from, html.rm .podw-leave-to { transform: none; }
</style>
