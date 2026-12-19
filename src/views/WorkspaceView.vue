<script setup lang="ts">
import {
  ArrowDownToLine,
  CircleCheck,
  Folder,
  History,
  Plus,
  RefreshCw,
  RotateCcw,
  Trash2,
  TriangleAlert,
  Undo2,
  Upload,
  X,
} from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { svnAdd, svnDeleteUnversioned, svnRevert, toCommandError } from "../api/svn";
import type { DiffFile, SvnStatus } from "../api/types";
import ConflictPanel from "../components/conflict/ConflictPanel.vue";
import DiffPanel from "../components/diff/DiffPanel.vue";
import PageTop from "../components/layout/PageTop.vue";
import Banner from "../components/ui/Banner.vue";
import Btn from "../components/ui/Btn.vue";
import Chip from "../components/ui/Chip.vue";
import ConfirmDialog from "../components/ui/ConfirmDialog.vue";
import EmptyState from "../components/ui/EmptyState.vue";
import ErrorState from "../components/ui/ErrorState.vue";
import FileStat from "../components/ui/FileStat.vue";
import ProgressBar from "../components/ui/ProgressBar.vue";
import SearchField from "../components/ui/SearchField.vue";
import Seg from "../components/ui/Seg.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import StatusBadge from "../components/ui/StatusBadge.vue";
import { openContextMenu } from "../composables/useContextMenu";
import { useNarrow } from "../composables/useNarrow";
import { useVirtualRows } from "../composables/useVirtualRows";
import { useConflictStore } from "../stores/conflict";
import { useToastStore } from "../stores/toast";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";
import { useWsViewStore } from "../stores/wsView";
import { conflictTag, plat, segEllipsis } from "../utils/conflict";
import { badgeKind, CAT_LABEL, CAT_ORDER, categoryOf, isCommitable, splitPath, type Cat } from "../utils/wc";

const router = useRouter();
const ws = useWorkspaceStore();
const wc = useWcStore();
const view = useWsViewStore();
const toast = useToastStore();
const cf = useConflictStore();

const path = computed(() => ws.currentPath ?? "");
const snap = computed(() => wc.snap(path.value));
const phase = computed(() => wc.busy(path.value));
const error = computed(() => wc.errors[path.value] ?? null);
const updating = computed(() => wc.updating !== null && wc.updating.path === path.value);
const firstLoad = computed(() => !snap.value && !error.value);
const refreshing = computed(() => phase.value === "refreshing");
const locked = computed(() => updating.value || view.confirm?.busy === true || lockedByConflict.value);

// ---- items ----
interface Item {
  s: SvnStatus;
  cat: Cat;
  name: string;
  dir: string;
}
const allItems = computed<Item[]>(() => {
  const out: Item[] = [];
  for (const s of snap.value?.items ?? []) {
    const cat = categoryOf(s);
    if (!cat) continue;
    out.push({ s, cat, ...splitPath(s.path) });
  }
  // Array.sort is stable: files keep the order svn gave (by path) inside each group.
  return out.sort((a, b) => CAT_ORDER.indexOf(a.cat) - CAT_ORDER.indexOf(b.cat));
});
const searched = computed(() => {
  const q = view.search.trim().toLowerCase();
  return q ? allItems.value.filter((i) => i.s.path.toLowerCase().includes(q)) : allItems.value;
});
const counts = computed(() => {
  const c: Record<Cat, number> = { conflict: 0, modified: 0, added: 0, untracked: 0, missing: 0 };
  for (const i of searched.value) c[i.cat]++;
  return c;
});
const shown = computed(() => (view.filter === "all" ? searched.value : searched.value.filter((i) => i.cat === view.filter)));

type Row = { t: "group"; cat: Cat; n: number } | { t: "file"; item: Item };
const rows = computed<Row[]>(() => {
  const out: Row[] = [];
  for (const cat of CAT_ORDER) {
    const list = shown.value.filter((i) => i.cat === cat);
    if (!list.length) continue;
    out.push({ t: "group", cat, n: list.length });
    for (const item of list) out.push({ t: "file", item });
  }
  return out;
});
const fileOrder = computed(() => rows.value.filter((r): r is Extract<Row, { t: "file" }> => r.t === "file").map((r) => r.item.s.path));
const itemByPath = computed(() => new Map(allItems.value.map((i) => [i.s.path, i])));
const conflictPaths = computed(() => allItems.value.filter((i) => i.cat === "conflict").map((i) => i.s.path));
watch(
  [conflictPaths, path],
  ([list, p]) => {
    if (!p || !snap.value) return;
    cf.observe(p, list);
    cf.prefetch(p, list);
  },
  { immediate: true },
);

/** What a row shows: a directory with a property conflict reads as its path and the property names. */
function rowView(item: Item) {
  const st = item.cat === "conflict" ? cf.get(path.value, item.s.path) : null;
  const d = st?.detail;
  const isDir = !!d?.is_dir && d.kind === "property";
  const dirText = isDir ? d!.props.map((p) => p.name).join("、") : item.s.path === "." || item.s.path === "" ? "根目录" : segEllipsis(item.dir, 64);
  const tag =
    item.cat === "conflict"
      ? conflictTag(d ?? null, item.s.conflict_kinds ?? (item.s.conflict_kind ? [item.s.conflict_kind] : []), cf.chosenCount(st), st?.save ?? "idle")
      : cf.resolvedTags[`${path.value}\u0000${item.s.path}`]
        ? { text: cf.resolvedTags[`${path.value}\u0000${item.s.path}`], tone: "ok" as const }
        : item.cat === "added" && item.s.history
          ? { text: "新增（带历史）", tone: "mine" as const }
          : null;
  return { isDir, name: isDir ? item.s.path : item.name, dir: dirText, tag };
}

// ---- virtual list ----
const listEl = ref<HTMLElement | null>(null);
const heights = computed(() => rows.value.map((r) => (r.t === "group" ? 26 : 30)));
const { range, total, onScroll, scrollIntoView } = useVirtualRows(heights, listEl);
const visibleRows = computed(() => rows.value.slice(range.value.start, range.value.end));

// ---- splitter ----
const wrapEl = ref<HTMLElement | null>(null);
const wrapH = ref(784);
let ro: ResizeObserver | null = null;
// Matches the design: 342px of 732 (1280x800 window), 232px of 536 (960x600).
const defaultH = computed(() => Math.round(wrapH.value * 0.561 - 69));
const listMax = computed(() => Math.max(96, Math.min(view.flistH ?? defaultH.value, wrapH.value - 190)));
const dragging = ref(false);
function startDrag(e: PointerEvent) {
  const startY = e.clientY;
  const startH = listMax.value;
  dragging.value = true;
  const el = e.currentTarget as HTMLElement;
  el.setPointerCapture(e.pointerId);
  const move = (ev: PointerEvent) => view.setFlistH(Math.max(96, Math.min(startH + ev.clientY - startY, wrapH.value - 190)));
  const up = (ev: PointerEvent) => {
    dragging.value = false;
    el.releasePointerCapture(ev.pointerId);
    el.removeEventListener("pointermove", move);
    el.removeEventListener("pointerup", up);
    view.setFlistH(view.flistH, true);
  };
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
}

// ---- selection ----
function pick(e: MouseEvent, p: string) {
  if (locked.value) return;
  const order = fileOrder.value;
  if (e.shiftKey && view.anchor && order.includes(view.anchor)) {
    const a = order.indexOf(view.anchor);
    const b = order.indexOf(p);
    view.selected = order.slice(Math.min(a, b), Math.max(a, b) + 1);
    view.focus = p;
  } else if (e.metaKey || e.ctrlKey) {
    if (view.selected.includes(p)) {
      view.selected = view.selected.filter((x) => x !== p);
      view.focus = view.selected[view.selected.length - 1] ?? null;
    } else {
      view.selected = [...view.selected, p];
      view.focus = p;
    }
    view.anchor = p;
  } else {
    view.selected = [p];
    view.focus = p;
    view.anchor = p;
  }
}
function onKey(e: KeyboardEvent) {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  e.preventDefault();
  const order = fileOrder.value;
  if (!order.length) return;
  const i = view.focus ? order.indexOf(view.focus) : -1;
  const next = order[Math.max(0, Math.min(order.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))];
  if (e.shiftKey && view.anchor) {
    const a = order.indexOf(view.anchor);
    const b = order.indexOf(next);
    view.selected = order.slice(Math.min(a, b), Math.max(a, b) + 1);
  } else {
    view.selected = [next];
    view.anchor = next;
  }
  view.focus = next;
  const ri = rows.value.findIndex((r) => r.t === "file" && r.item.s.path === next);
  scrollIntoView(ri);
}

// Keep the selection valid after every list change; pick a default file when nothing is focused.
function ensureFocus() {
  const known = new Set(allItems.value.map((i) => i.s.path));
  view.selected = view.selected.filter((p) => known.has(p));
  if (view.focus && !known.has(view.focus)) view.focus = view.selected[view.selected.length - 1] ?? null;
  const visible = new Set(fileOrder.value);
  if (view.focus && !visible.has(view.focus) && view.selected.length === 0) view.focus = null;
  if (!view.focus) {
    const pickFrom = shown.value;
    const first = pickFrom.find((i) => i.cat === "modified" || i.cat === "added") ?? pickFrom[0];
    if (first) {
      view.focus = first.s.path;
      view.selected = [first.s.path];
      view.anchor = first.s.path;
    }
  }
}
watch([allItems, () => view.filter, () => view.search], ensureFocus, { immediate: true });

// ---- update result banner / highlight ----
const result = computed(() => (wc.updateResult && wc.updateResult.path === path.value && !wc.updateResult.closed ? wc.updateResult.result : null));
const conflictSet = computed(() => new Set(result.value?.conflicts ?? []));
let closeTimer = 0;
watch(result, (r) => {
  window.clearTimeout(closeTimer);
  if (!r) return;
  if (r.conflicts.length === 0) closeTimer = window.setTimeout(() => wc.closeUpdateResult(), 5000);
  else {
    const first = r.conflicts.find((p) => itemByPath.value.has(p)) ?? allItems.value.find((i) => i.cat === "conflict")?.s.path;
    if (first) {
      view.filter = "all";
      view.search = "";
      view.selected = [first];
      view.focus = first;
      view.anchor = first;
    }
  }
});
onBeforeUnmount(() => window.clearTimeout(closeTimer));

// ---- diff panel ----
const focusItem = computed(() => (view.focus ? itemByPath.value.get(view.focus) ?? null : null));
const curDiff = ref<DiffFile | null>(null);
const narrow = useNarrow();
const mode = computed<"split" | "inline">(() => view.diffMode ?? (narrow.value || focusItem.value?.cat === "conflict" ? "inline" : "split"));
const showSeg = computed(() => !!focusItem.value && focusItem.value.cat !== "untracked" && !!curDiff.value && !curDiff.value.binary && curDiff.value.too_large == null);
const focusStat = computed(() => (focusItem.value ? snap.value?.stats[focusItem.value.s.path] ?? null : null));
const baseLabel = computed(() => (snap.value?.revision != null ? `基准 r${snap.value.revision}` : "基准"));
watch(snap, () => view.stamp++);
watch(() => view.focus, () => (curDiff.value = null));

// ---- actions ----
const canRefresh = computed(() => !firstLoad.value && !updating.value && !lockedByConflict.value);
const hasError = computed(() => !!error.value);
const commitable = computed(() => allItems.value.filter((i) => isCommitable(i.cat)).length);
const canUpdate = computed(() => !firstLoad.value && !refreshing.value && !updating.value && !hasError.value && !lockedByConflict.value);
const canCommit = computed(() => canUpdate.value && commitable.value > 0);

function refresh() {
  if (path.value) void wc.refresh(path.value);
}
async function update() {
  if (!path.value || !canUpdate.value) return;
  await wc.runUpdate(path.value);
}
async function doCleanup() {
  if (await wc.cleanup(path.value)) refresh();
}

const selectedItems = computed(() => view.selected.map((p) => itemByPath.value.get(p)).filter((i): i is Item => !!i));
const revertable = computed(() => selectedItems.value.filter((i) => i.cat !== "untracked"));
const deletable = computed(() => selectedItems.value.filter((i) => i.cat === "untracked"));
const multi = computed(() => view.selected.length >= 2);

function askRevert(files: string[]) {
  if (!files.length || locked.value) return;
  view.confirm = { kind: "revert", files: withRevertedChildren(files), busy: false };
}
/** Added / deleted / replaced directories are reverted together with everything below them, so list those items too. */
function withRevertedChildren(files: string[]): string[] {
  const out = new Set(files);
  const whole = files.filter((p) => ["added", "deleted", "replaced"].includes(itemByPath.value.get(p)?.s.status_code ?? ""));
  if (whole.length) {
    for (const i of allItems.value) {
      if (i.cat !== "untracked" && whole.some((d) => i.s.path.startsWith(`${d}/`))) out.add(i.s.path);
    }
  }
  return [...out];
}
function askDelete(files: string[]) {
  if (!files.length || locked.value) return;
  view.confirm = { kind: "delete", files, busy: false };
}
async function addFile(p: string) {
  if (locked.value || refreshing.value) return;
  try {
    await svnAdd(path.value, [p]);
    toast.success("已加入版本控制");
  } catch (e) {
    toast.error(toCommandError(e).message);
  }
  refresh();
}
async function confirmRun() {
  const c = view.confirm;
  if (!c) return;
  c.busy = true;
  try {
    if (c.kind === "revert") {
      await svnRevert(path.value, c.files);
      toast.success(`已还原 ${c.files.length} 个文件`);
    } else {
      await svnDeleteUnversioned(path.value, c.files);
      toast.success(plat(`已把 ${c.files.length} 个文件移到回收站`));
    }
    view.confirm = null;
    view.selected = [];
    view.focus = null;
  } catch (e) {
    view.confirm = null;
    toast.error(toCommandError(e).message);
  }
  refresh();
}
const confirmItems = computed(() => (view.confirm?.files ?? []).map((p) => itemByPath.value.get(p)).filter((i): i is Item => !!i));
const confirmDesc = computed(() =>
  view.confirm?.kind === "delete"
    ? plat("以下文件尚未加入版本控制，删除后会移到回收站，可以从回收站找回。")
    : `还原后将丢弃以下文件的本地修改并恢复到基准版本${snap.value?.revision != null ? ` r${snap.value.revision}` : ""}，未提交的改动将会丢失。`,
);

/** Right-click menu: files with history (not untracked, not newly added) open their log. */
function onRowMenu(e: MouseEvent, item: Item) {
  if (locked.value) return;
  // Right-clicking a row outside the selection selects just that row; inside a multi-selection it keeps it.
  if (!view.selected.includes(item.s.path)) {
    view.selected = [item.s.path];
    view.focus = item.s.path;
    view.anchor = item.s.path;
  }
  if (item.cat === "untracked" || item.cat === "added") return;
  openContextMenu(e, [
    { label: "查看此文件的历史", icon: History, run: () => void router.push({ name: "history", query: { path: item.s.path } }) },
  ]);
}

function goIncoming() {
  void router.push({ name: "history", query: { incoming: "1" } });
}

// ---- lifecycle ----
function onFocus() {
  if (path.value && !locked.value && phase.value === "idle" && !view.confirm) void wc.refresh(path.value, { quiet: true });
}
onMounted(() => {
  window.addEventListener("focus", onFocus);
  if (wrapEl.value && typeof ResizeObserver !== "undefined") {
    ro = new ResizeObserver(() => (wrapH.value = wrapEl.value?.clientHeight || wrapH.value));
    ro.observe(wrapEl.value);
  }
  wrapH.value = wrapEl.value?.clientHeight || wrapH.value;
});
onBeforeUnmount(() => {
  window.removeEventListener("focus", onFocus);
  ro?.disconnect();
});
watch(
  path,
  (p, old) => {
    if (old && p !== old) view.reset();
    if (p) void wc.refresh(p);
  },
  { immediate: true },
);

const incomingText = computed(() => {
  const inc = snap.value?.incoming;
  if (!inc) return "";
  if (narrow.value) return `服务器上有 ${inc.count} 个新版本`;
  return `服务器上有 ${inc.count} 个新版本（最新 r${inc.head}${inc.author ? `，${inc.author}` : ""}）`;
});
const updatingText = computed(() => {
  const inc = snap.value?.incoming;
  const done = wc.updating?.filesDone ?? 0;
  return `正在更新到最新版本${inc ? ` r${inc.head}` : ""}，已接收 ${done} 个文件`;
});
const resultText = computed(() => {
  const r = result.value;
  if (!r) return "";
  if (r.conflicts.length) return narrow.value ? `已更新到 r${r.revision}，有 ${r.conflicts.length} 个冲突，点选冲突项即可在下方解决` : `已更新到 r${r.revision}，有 ${r.conflicts.length} 个冲突，点选冲突项即可在下方直接解决`;
  return `已更新到 r${r.revision}，${r.changed} 个文件有改动`;
});
const conflictCount = computed(() => counts.value.conflict);
const onlyConflicts = computed(() => view.filter === "conflict");
function showConflicts() {
  view.filter = "conflict";
  view.search = "";
  const first = allItems.value.find((i) => i.cat === "conflict");
  if (first && !(view.focus && itemByPath.value.get(view.focus)?.cat === "conflict")) {
    view.selected = [first.s.path];
    view.focus = first.s.path;
    view.anchor = first.s.path;
  }
}
const doneBanner = computed(() => (cf.done && cf.done.path === path.value ? cf.done : null));
const filterHint = computed(() => {
  if (focusSaving.value) return "正在写入并标记已解决";
  return conflictCount.value === 1 ? "剩余最后 1 个冲突项" : "已筛选冲突项，标记已解决后自动移出此列表";
});
const focusSaving = computed(() => !!view.focus && cf.get(path.value, view.focus)?.save === "saving");
const lockedByConflict = computed(() => focusSaving.value);

const subText = computed(() => {
  const u = ws.current?.url ?? "";
  return narrow.value ? u.split("/").slice(-2).join("/") : u;
});

const SK_ROWS = [
  [248, 260, 44], [186, 210, 44], [214, 236, 52], [196, 220, 36], [168, 190, 40], [224, 205, 0], [176, 184, 0], [204, 192, 0],
];
const SK_GROUPS = [46, 40, 52, 40];
const SK_LINES = [68, 82, 54, 76, 42, 88, 61, 49, 72, 36];
</script>

<template>
  <PageTop title="工作区" :sub="narrow && onlyConflicts && conflictCount ? '' : subText">
    <template v-if="narrow && onlyConflicts && conflictCount" #after>
      <Chip active tone="conflict" :count="conflictCount" @click="view.filter = 'all'">冲突</Chip>
    </template>
    <template v-if="multi && !firstLoad && !hasError">
      <Btn :disabled="!revertable.length || locked" dim @click="askRevert(revertable.map((i) => i.s.path))"><Undo2 class="ic sm" />还原所选</Btn>
      <Btn v-if="deletable.length" :disabled="locked" dim @click="askDelete(deletable.map((i) => i.s.path))"><Trash2 class="ic sm" />删除所选未跟踪</Btn>
    </template>
    <Btn v-if="narrow && onlyConflicts && conflictCount" size="xs" dim @click="view.filter = 'all'">查看全部</Btn>
    <Btn :loading="refreshing" :disabled="!canRefresh" dim title="刷新" @click="refresh">
      <RefreshCw v-if="!refreshing" class="ic sm" /><template v-if="!narrow || refreshing">{{ refreshing ? "刷新中" : "刷新" }}</template>
    </Btn>
    <Btn :loading="updating" :disabled="!canUpdate && !updating" dim @click="update">
      <ArrowDownToLine v-if="!updating" class="ic sm" />{{ updating ? "更新中" : "更新" }}
    </Btn>
    <Btn variant="primary" :disabled="!canCommit" dim @click="router.push('/commit')"><Upload class="ic sm inv" />提交</Btn>
  </PageTop>

  <div class="ws-body" ref="wrapEl">
    <!-- 提示条 -->
    <template v-if="updating">
      <Banner kind="info">
        <RefreshCw class="ic sm tint-blue spin" />
        <span>{{ updatingText }}</span>
      </Banner>
      <ProgressBar />
    </template>
    <Banner v-else-if="result" :kind="result.conflicts.length ? 'err' : 'ok'">
      <TriangleAlert v-if="result.conflicts.length" class="ic sm tint-red" />
      <CircleCheck v-else class="ic sm tint-green" />
      <span class="banner-title trunc">{{ resultText }}</span>
      <span class="grow" />
      <Btn v-if="result.conflicts.length && !onlyConflicts" variant="default" class="danger-soft" size="xs" @click="showConflicts">仅看冲突（{{ conflictCount || result.conflicts.length }}）</Btn>
      <button type="button" class="banner-close" aria-label="关闭" @click="wc.closeUpdateResult()"><X :class="['ic sm', result.conflicts.length ? 'tint-red' : 'tint-green']" /></button>
    </Banner>
    <Banner v-else-if="doneBanner" kind="ok">
      <CircleCheck class="ic sm tint-green" />
      <span class="banner-title trunc">全部 {{ doneBanner.total }} 个冲突已解决，当前工作副本有 {{ commitable }} 个改动可以提交</span>
      <span class="grow" />
      <Btn variant="primary" size="xs" @click="router.push('/commit')">前往提交</Btn>
      <button type="button" class="banner-close" aria-label="关闭" @click="cf.closeDone()"><X class="ic sm tint-green" /></button>
    </Banner>
    <div v-else-if="snap?.incoming && !error" class="incoming">
      <ArrowDownToLine class="ic tint-blue sm" /><span>{{ incomingText }}</span><span class="grow" />
      <button type="button" class="link link-btn" @click="goIncoming">查看传入日志</button>
    </div>

    <!-- 首次加载：骨架屏 -->
    <template v-if="firstLoad">
      <div class="filters">
        <div class="chips">
          <Skeleton shape="pill" :w="62" /><Skeleton v-for="w in [58, 58, 68, 58]" :key="w" shape="pill" class="soft" :w="w" />
        </div>
        <Skeleton shape="input" class="soft" />
      </div>
      <div class="flist" style="height: 342px">
        <template v-for="(g, gi) in SK_GROUPS" :key="gi">
          <div class="fgroup"><Skeleton :w="g" :h="10" /></div>
          <div v-for="(r, ri) in SK_ROWS.slice(gi === 0 ? 0 : gi === 1 ? 3 : gi === 2 ? 5 : 7, gi === 0 ? 3 : gi === 1 ? 5 : gi === 2 ? 7 : 8)" :key="ri" class="frow">
            <Skeleton shape="sq" /><Skeleton :w="r[0]" /><Skeleton class="soft" :w="r[1]" /><span class="grow" /><Skeleton v-if="r[2]" class="soft" :w="r[2]" />
          </div>
        </template>
      </div>
      <div class="splitter"><span /></div>
      <div class="dwrap">
        <div class="dhead">
          <Skeleton shape="sq" /><Skeleton :w="180" /><Skeleton class="soft" :w="210" /><span class="grow" /><Skeleton class="soft seg-box" />
        </div>
        <div class="diff2">
          <div v-for="side in 2" :key="side" class="dcol">
            <div class="dcol-h"><Skeleton :w="side === 1 ? 72 : 64" :h="10" /></div>
            <div v-for="(w, i) in SK_LINES" :key="i" class="sk-line"><Skeleton class="soft sk-ln" /><Skeleton :w="`${w}%`" :class="i % 2 ? 'soft' : ''" /></div>
          </div>
        </div>
      </div>
    </template>

    <!-- 出错 -->
    <template v-else-if="error">
      <div v-if="error.kind === 'empty_output'" class="state-box">
        <div class="state-ic warn"><TriangleAlert class="ic md tint-amber lg" /></div>
        <h3 class="state-title">未获取到 SVN 输出</h3>
        <p class="state-desc">svn 命令已成功退出，但没有任何输出。这可能是终端加密或防泄漏软件拦截导致，请联系管理员把 OpenSvn 加入白名单后重试。</p>
        <pre class="state-code selectable" style="color: var(--ink2)">执行命令：svn status --xml --non-interactive
退出码：0，标准输出为空（0 字节）</pre>
        <div class="state-acts"><Btn variant="primary" :loading="phase !== 'idle'" @click="refresh"><RefreshCw v-if="phase === 'idle'" class="ic sm inv" />重试</Btn></div>
      </div>
      <ErrorState
        v-else
        title="读取工作副本状态失败"
        :desc="error.kind === 'locked' ? '工作副本当前处于锁定状态，可能是上次操作被中断导致。先执行清理再重试。' : error.kind === 'not_working_copy' ? '这个目录不是有效的工作副本。' : ''"
        :detail="error.message"
      >
        <Btn v-if="error.kind === 'locked'" variant="primary" @click="doCleanup"><RotateCcw class="ic sm inv" />清理（cleanup）</Btn>
        <Btn :variant="error.kind === 'locked' ? 'default' : 'primary'" :loading="phase !== 'idle'" @click="refresh">
          <RefreshCw v-if="phase === 'idle'" :class="['ic sm', { inv: error.kind !== 'locked' }]" />重试
        </Btn>
      </ErrorState>
    </template>

    <!-- 干净 -->
    <EmptyState v-else-if="allItems.length === 0" title="工作副本是干净的" desc="没有未提交的修改、新增或冲突文件。" tone="ok">
      <template #icon><CircleCheck class="ic lg tint-green" /></template>
      <div v-if="snap?.revision != null" class="state-rev"><span>当前版本</span><span class="mono" style="font-weight: 700; color: var(--ink)">r{{ snap.revision }}</span></div>
    </EmptyState>

    <!-- 列表 + 差异 -->
    <template v-else>
      <div v-if="!(narrow && onlyConflicts && conflictCount)" :class="['filters', { 'dim-lock': updating || lockedByConflict }]">
        <div class="chips">
          <Chip :active="view.filter === 'all'" :count="searched.length" @click="view.filter = 'all'">全部</Chip>
          <Chip v-for="c in CAT_ORDER" :key="c" :active="view.filter === c" :tone="c === 'conflict' ? 'conflict' : undefined" :count="counts[c]" @click="view.filter = view.filter === c ? 'all' : c">{{ CAT_LABEL[c] }}</Chip>
        </div>
        <span v-if="onlyConflicts && conflictCount" class="muted filter-hint">{{ filterHint }}</span>
        <SearchField v-else v-model="view.search" placeholder="筛选文件名或路径" />
      </div>
      <ProgressBar v-if="refreshing" />
      <div
        ref="listEl"
        :class="['flist', { 'dim-lock': updating || lockedByConflict }]"
        :style="{ maxHeight: listMax + 'px', borderTop: refreshing ? '0' : undefined }"
        tabindex="0"
        @scroll.passive="onScroll"
        @keydown="onKey"
      >
        <div v-if="rows.length === 0" class="list-empty">没有符合条件的文件 <button type="button" class="link-btn" @click="((view.filter = 'all'), (view.search = ''))">清除筛选</button></div>
        <div v-else class="flist-inner" :style="{ height: total + 'px' }">
          <div class="flist-rows" :style="{ transform: `translateY(${range.top}px)` }">
            <template v-for="(r, i) in visibleRows" :key="range.start + i + (r.t === 'group' ? r.cat : r.item.s.path)">
              <div v-if="r.t === 'group'" class="fgroup"><span class="fg-name">{{ CAT_LABEL[r.cat] }}</span><span class="fg-n">{{ r.n }}</span></div>
              <div
                v-else
                :class="['frow', { sel: view.selected.includes(r.item.s.path), 'hl-conflict': conflictSet.has(r.item.s.path) }]"
                @click="pick($event, r.item.s.path)"
                @contextmenu="onRowMenu($event, r.item)"
              >
                <StatusBadge :kind="badgeKind(r.item.s)" />
                <Folder v-if="rowView(r.item).isDir" class="ic sm tint-amber" />
                <span :class="['f-name trunc', { mono: rowView(r.item).isDir }]">{{ rowView(r.item).name }}</span>
                <span class="f-dir mono trunc" :title="r.item.s.path">{{ rowView(r.item).dir }}</span>
                <span v-if="rowView(r.item).tag" :class="['tag', 'row-tag', rowView(r.item).tag!.tone]">{{ rowView(r.item).tag!.text }}</span>
                <FileStat v-else :stat="snap?.stats[r.item.s.path]" />
                <span v-if="!updating && r.item.cat !== 'conflict' && (r.item.cat === 'untracked' || (view.selected.length === 1 && view.selected[0] === r.item.s.path))" class="row-act">
                  <template v-if="r.item.cat === 'untracked'">
                    <Btn size="xs" variant="ghost" :disabled="refreshing || locked" dim @click.stop="addFile(r.item.s.path)"><Plus class="ic sm" />加入</Btn>
                    <Btn v-if="view.selected.includes(r.item.s.path)" size="xs" variant="ghost" icon :disabled="refreshing || locked" dim title="移到回收站" @click.stop="askDelete([r.item.s.path])"><Trash2 class="ic sm" /></Btn>
                  </template>
                  <Btn v-else size="xs" variant="ghost" :disabled="refreshing || locked" dim @click.stop="askRevert([r.item.s.path])"><Undo2 class="ic sm" />还原</Btn>
                </span>
              </div>
            </template>
          </div>
        </div>
      </div>
      <div :class="['splitter', { drag: dragging }]" role="separator" aria-orientation="horizontal" @pointerdown="startDrag"><span /></div>
      <div :class="['dwrap', { 'dim-lock': updating }]">
        <ConflictPanel
          v-if="focusItem && focusItem.cat === 'conflict'"
          :path="path"
          :file="focusItem.s.path"
          :name="focusItem.name"
          :dir="focusItem.dir"
          :stat="focusStat"
          :stamp="view.stamp"
        />
        <template v-else-if="focusItem">
          <div class="dhead">
            <StatusBadge :kind="badgeKind(focusItem.s)" /><span class="dh-name">{{ focusItem.name }}</span><span class="dh-dir mono trunc">{{ focusItem.dir }}</span>
            <span v-if="curDiff?.too_large != null" class="dh-size">{{ (curDiff.too_large / 1024 / 1024).toFixed(1) }} MB</span>
            <FileStat v-else :stat="focusStat" />
            <Seg v-if="showSeg" :options="[{ value: 'split', label: '并排' }, { value: 'inline', label: '行内' }]" :model-value="mode" @update:model-value="view.diffMode = $event" />
          </div>
          <DiffPanel
            :path="path"
            :file="focusItem.s.path"
            :mode="mode"
            :stamp="view.stamp"
            :untracked="focusItem.cat === 'untracked'"
            :base-label="baseLabel"
            @loaded="curDiff = $event"
          />
        </template>
        <div v-else class="state-box compact"><p class="state-desc">选择一个文件查看差异</p></div>
      </div>
    </template>
  </div>

  <ConfirmDialog
    :open="!!view.confirm"
    :title="view.confirm?.kind === 'delete' ? `删除 ${view.confirm.files.length} 个未跟踪文件` : `还原 ${view.confirm?.files.length ?? 0} 个文件`"
    :desc="confirmDesc"
    :icon="view.confirm?.kind === 'delete' ? Trash2 : Undo2"
    :confirm-label="view.confirm?.kind === 'delete' ? plat('移到回收站') : '还原'"
    :busy="view.confirm?.busy"
    @confirm="confirmRun"
    @close="view.confirm = null"
  >
    <div v-for="i in confirmItems" :key="i.s.path" class="mfile">
      <StatusBadge :kind="badgeKind(i.s)" />
      <div class="mfile-info"><span class="mfile-name trunc">{{ i.name }}</span><span class="mfile-dir mono trunc">{{ i.dir }}</span></div>
      <FileStat :stat="snap?.stats[i.s.path]" />
    </div>
  </ConfirmDialog>
</template>
