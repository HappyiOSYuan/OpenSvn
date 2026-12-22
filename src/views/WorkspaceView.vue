<script setup lang="ts">
import { useMoreBelow } from "../composables/useMoreBelow";
import {
  ExternalLink,
  ArchiveRestore,
  Eye,
  GitCompareArrows,
  ScrollText,
  Terminal,
  ChevronDown,
  CircleCheck,
  Copy,
  Ellipsis,
  FilePenLine,
  FileDown,
  FileInput,
  FileSearch,
  FolderOpen,
  GitBranch,
  GitBranchPlus,
  GitMerge,
  History,
  Info,
  Merge,
  Package,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  SearchX,
  Trash2,
  TriangleAlert,
  Undo2,
  Server,
  X,
  FolderTree,
} from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, type Component } from "vue";
import { useRouter } from "vue-router";
import { useRepoStore } from "../stores/repo";
import { svnAdd, svnDeleteUnversioned, svnRevert, toCommandError } from "../api/svn";
import type { DiffFile, SvnStatus } from "../api/types";
import FileRow from "../components/changelist/FileRow.vue";
import DiffPanel from "../components/diff/DiffPanel.vue";
import PatchRejNote from "../components/patch/PatchRejNote.vue";
import DiffTools from "../components/diff/DiffTools.vue";
import DiffSkeleton from "../components/diff/DiffSkeleton.vue";
import FilesView from "../components/files/FilesView.vue";
import StashDialog from "../components/stash/StashDialog.vue";
import StashPreview from "../components/stash/StashPreview.vue";
import SnapNote from "../components/timemachine/SnapNote.vue";
import TmDrawer from "../components/timemachine/TmDrawer.vue";
import TmPreview from "../components/timemachine/TmPreview.vue";
import { MB50 } from "../components/timemachine/tmUtil";
import Btn from "../components/ui/Btn.vue";
import Chip from "../components/ui/Chip.vue";
import ConfirmDialog from "../components/ui/ConfirmDialog.vue";
import Dialog from "../components/ui/Dialog.vue";
import EmptyState from "../components/ui/EmptyState.vue";
import ErrorState from "../components/ui/ErrorState.vue";
import WcFormatCard from "../components/access/WcFormatCard.vue";
import { useAccessStore } from "../stores/access";
import FileStat from "../components/ui/FileStat.vue";
import Seg from "../components/ui/Seg.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import { useNarrow } from "../composables/useNarrow";
import { useVirtualRows } from "../composables/useVirtualRows";
import { UNREACH_RE, useRelocateStore } from "../stores/relocate";
import MergeRibbon from "../components/branch/MergeRibbon.vue";
import { useBranchStore } from "../stores/branch";
import { useMergeStore } from "../stores/merge";
import { useConflictStore } from "../stores/conflict";
import { usePodStore } from "../stores/pod";
import { usePatchStore } from "../stores/patch";
import { useStashStore } from "../stores/stash";
import { useTmStore } from "../stores/timemachine";
import { useSettingsStore } from "../stores/settings";
import { useFilesStore } from "../stores/files";
import { useWcStore } from "../stores/wc";
import { useOpenFileStore } from "../stores/openFile";
import { useWorkspaceStore } from "../stores/workspace";
import { useWsViewStore } from "../stores/wsView";
import { useCmdlogStore } from "../stores/cmdlog";
import { useExtrasStore, type QlItem } from "../stores/extras";
import { isImageName } from "../utils/extras";
import { useTimelineStore } from "../stores/timeline";
import { formatSize } from "../utils/format";
import { conflictTag, fileManagerName, plat, segEllipsis, trashName } from "../utils/conflict";
import { revealInFolder } from "../api/bridge";
import { copyText } from "../utils/clipboard";
import { badgeKind, CAT_LABEL, CAT_ORDER, categoryOf, splitPath, type Cat } from "../utils/wc";
import "../styles/workspace.css";
import "../styles/changelist.css";
import "../styles/files.css";

const router = useRouter();
const rp = useRepoStore();
const ws = useWorkspaceStore();
const wc = useWcStore();
const settings = useSettingsStore();
const view = useWsViewStore();
const extras = useExtrasStore();
const tls = useTimelineStore();
const cmdlog = useCmdlogStore();
const pod = usePodStore();
const cf = useConflictStore();
const tm = useTmStore();
const br = useBranchStore();
const mg = useMergeStore();
const rl = useRelocateStore();
const pt = usePatchStore();
const unreach = computed(() => UNREACH_RE.test(wc.updateFail?.message ?? ""));
const st = useStashStore();
const narrow = useNarrow();
const files = useFilesStore();

const access = useAccessStore();
const path = computed(() => ws.currentPath ?? "");
/** 工作副本比本机 svn 旧或新：整块画布换成格式卡。 */
const fmtIssue = computed(() => access.issueOf(path.value));
const snap = computed(() => wc.snap(path.value));
const phase = computed(() => wc.busy(path.value));
const error = computed(() => wc.errors[path.value] ?? null);
const updating = computed(() => wc.updating !== null && wc.updating.path === path.value);
const tab = computed(() => (path.value ? files.tabOf(path.value) : "changes"));
const allTab = computed(() => tab.value === "all");
const searchModel = computed({
  get: () => (allTab.value && path.value ? files.of(path.value).search : view.search),
  set: (v: string) => {
    if (allTab.value && path.value) files.of(path.value).search = v;
    else view.search = v;
  },
});
const firstLoad = computed(() => !snap.value && !error.value);
const refreshing = computed(() => phase.value === "refreshing");
/** A write operation of this page is running (revert, delete, add, cleanup). */
const working = ref<"" | "revert" | "delete" | "add" | "cleanup">("");
const locked = computed(() => updating.value || working.value !== "" || view.confirm?.busy === true || tm.busy !== "" || !!br.switching);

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
    // A move is a delete plus an add with history: one row, shown on the new name.
    if (s.moved_to && s.status_code === "deleted") continue;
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
const chipCats = computed(() => CAT_ORDER.filter((c) => counts.value[c] > 0 || view.filter === c));

// 500 个改动：先渲染 120 行，向下滚动继续加载
const STEP = 120;
const loadedN = ref(STEP);
watch([() => view.filter, () => view.search, path], () => (loadedN.value = STEP));

type Row = { t: "group"; cat: Cat; n: number; folded: boolean } | { t: "file"; item: Item };
const rows = computed<Row[]>(() => {
  const out: Row[] = [];
  let files = 0;
  for (const cat of CAT_ORDER) {
    const list = shown.value.filter((i) => i.cat === cat);
    if (!list.length) continue;
    const folded = !!view.fold[cat];
    out.push({ t: "group", cat, n: list.length, folded });
    if (folded) continue;
    for (const item of list) {
      if (files >= loadedN.value) break;
      out.push({ t: "file", item });
      files++;
    }
  }
  return out;
});
const moreN = computed(() => {
  const open = shown.value.filter((i) => !view.fold[i.cat]).length;
  const have = rows.value.filter((r) => r.t === "file").length;
  return Math.max(0, open - have);
});
const fileOrder = computed(() => rows.value.filter((r): r is Extract<Row, { t: "file" }> => r.t === "file").map((r) => r.item.s.path));
const pairByPath = computed(() => {
  const m = new Map<string, ReturnType<typeof files.pairOf>>();
  if (!path.value) return m;
  for (const c of files.livePairs(path.value)) {
    m.set(c.missing, c);
    m.set(c.untracked, c);
  }
  return m;
});
const pairList = computed(() => (path.value ? files.livePairs(path.value) : []));
watch(
  () => [path.value, snap.value?.items.some((x) => x.status === "missing") && snap.value?.items.some((x) => x.status === "unversioned")],
  ([p, both]) => {
    if (p && both) void files.loadPairs(p as string);
  },
  { immediate: true },
);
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
  const from = item.s.moved_from;
  const fromText = from ? (splitPath(from).dir === item.dir ? `改名自 ${splitPath(from).name}` : `移动自 ${from}`) : "";
  const dirText = isDir ? d!.props.map((p) => p.name).join("、") : fromText ? fromText : item.s.path === "." || item.s.path === "" ? "根目录" : segEllipsis(item.dir, 64);
  const resolved = cf.resolvedTags[`${path.value}\u0000${item.s.path}`];
  let tag: { text: string; cls: string; check?: boolean } | null = null;
  const mark = tm.marks[item.s.path];
  const rejN = pt.rejectOf(path.value, item.s.path)?.hunks.length;
  if (mark) tag = { text: mark.label, cls: "ok", check: true };
  else if (rejN) tag = { text: `${rejN} 处没打上`, cls: "mod" };
  else if (item.cat === "conflict") {
    const t = conflictTag(d ?? null, item.s.conflict_kinds ?? (item.s.conflict_kind ? [item.s.conflict_kind] : []), cf.chosenCount(st), st?.save ?? "idle");
    tag = { text: t.text, cls: ({ err: "conf", warn: "mod", ok: "ok", mine: "pri", neutral: "neu" } as const)[t.tone] };
  } else if (resolved) tag = { text: resolved, cls: "ok", check: true };
  else if ((item.cat === "missing" || item.cat === "untracked") && pairByPath.value.get(item.s.path)) tag = { text: "可能改名", cls: "mod" };
  else if (item.cat === "added" && item.s.history) tag = { text: "新增（带历史）", cls: "pri" };
  else if (item.cat === "missing") tag = { text: "磁盘上没有", cls: "neu" };
  else if (item.cat === "modified" && item.s.status_code === "normal" && item.s.prop_status !== "none") tag = { text: "属性", cls: "neu" };
  if (!tag && !isDir && isImageName(item.s.path) && item.cat !== "missing" && item.cat !== "conflict") {
    tag = extras.imgChanged[`${path.value}\u0000${item.s.path}`] ? { text: "尺寸、格式变了", cls: "mod" } : { text: "图片", cls: "neu" };
  }
  return { isDir, name: isDir ? item.s.path : item.name, dir: dirText, tag };
}
const BADGE = { conflict: "C", prop: "C", modified: "M", added: "A", untracked: "U", missing: "X", deleted: "D" } as const;
const BADGE_CH = { conflict: "C", prop: "C", modified: "M", added: "A", untracked: "?", missing: "!", deleted: "D" } as const;
const BADGE_LABEL = { conflict: "冲突", prop: "属性冲突", modified: "已修改", added: "新增", untracked: "未跟踪", missing: "缺失", deleted: "删除" } as const;
const bk = (s: SvnStatus) => badgeKind(s);

// ---- virtual list ----
const listEl = ref<HTMLElement | null>(null);
const heights = computed(() => rows.value.map((r) => (r.t === "group" ? 30 : 32)));
const { range, total, onScroll, scrollIntoView } = useVirtualRows(heights, listEl);
const visibleRows = computed(() => rows.value.slice(range.value.start, range.value.end));
function onListScroll() {
  onScroll();
  const el = listEl.value;
  if (el && moreN.value > 0 && el.scrollTop + el.clientHeight >= el.scrollHeight - 240) loadedN.value += STEP;
}

// ---- selection ----
const multi = computed(() => view.multiMode || view.selected.length >= 2);
const selSet = computed(() => new Set(view.selected));
function toggleCheck(p: string, fresh = false) {
  if (locked.value) return;
  // Entering multi-select from the badge starts a new selection; Cmd / Ctrl click adds to the current one.
  if (fresh && !multi.value) view.selected = [];
  view.multiMode = true;
  view.selected = view.selected.includes(p) ? view.selected.filter((x) => x !== p) : [...view.selected, p];
  view.focus = view.selected.includes(p) ? p : (view.selected[view.selected.length - 1] ?? view.focus);
  view.anchor = p;
}
function pick(e: MouseEvent, p: string) {
  if (locked.value) return;
  const order = fileOrder.value;
  if (e.shiftKey && view.anchor && order.includes(view.anchor)) {
    const a = order.indexOf(view.anchor);
    const b = order.indexOf(p);
    view.selected = order.slice(Math.min(a, b), Math.max(a, b) + 1);
    view.focus = p;
    view.multiMode = true;
  } else if (e.metaKey || e.ctrlKey || multi.value) {
    toggleCheck(p);
  } else {
    view.selected = [p];
    view.focus = p;
    view.anchor = p;
  }
}
function clearMulti() {
  view.multiMode = false;
  view.selected = view.focus ? [view.focus] : [];
}
function onKey(e: KeyboardEvent) {
  const order = fileOrder.value;
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    if (!order.length) return;
    const i = view.focus ? order.indexOf(view.focus) : -1;
    const next = order[Math.max(0, Math.min(order.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))];
    if (e.shiftKey && view.anchor) {
      const a = order.indexOf(view.anchor);
      const b = order.indexOf(next);
      view.selected = order.slice(Math.min(a, b), Math.max(a, b) + 1);
      view.multiMode = true;
    } else if (!multi.value) {
      view.selected = [next];
      view.anchor = next;
    }
    view.focus = next;
    scrollToPath(next);
  } else if (e.key === " " && view.focus) {
    e.preventDefault();
    if (extras.ql.open) return;
    quickLook();
  } else if (e.key === "Delete" || (e.key === "Backspace" && e.metaKey)) {
    e.preventDefault();
    actOn(selectedItems.value.length ? selectedItems.value : focusItem.value ? [focusItem.value] : []);
  } else if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) {
    e.preventDefault();
    const it = focusItem.value;
    const el = listEl.value?.querySelector<HTMLElement>(".ws-row.focus");
    const r = (el ?? listEl.value)?.getBoundingClientRect();
    if (it && r) openRowMenu(it, r.left + 40, r.bottom - 4);
  }
}
function scrollToPath(p: string) {
  scrollIntoView(rows.value.findIndex((r) => r.t === "file" && r.item.s.path === p));
}
/** Delete key: revert tracked files, or delete untracked ones (both ask first). */
function actOn(items: Item[]) {
  const rev = items.filter((i) => i.cat !== "untracked");
  const del = items.filter((i) => i.cat === "untracked");
  if (rev.length) askRevert(rev.map((i) => i.s.path));
  else if (del.length) askDelete(del.map((i) => i.s.path));
}

// Keep the selection valid after every list change; pick a default file when nothing is focused.
function ensureFocus() {
  // Search or filter matches nothing: the right side must not keep showing the previous file.
  if (allItems.value.length > 0 && shown.value.length === 0) {
    view.selected = [];
    view.focus = null;
    view.multiMode = false;
    return;
  }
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
  if (view.selected.length === 0) view.multiMode = false;
}
watch([allItems, () => view.filter, () => view.search], ensureFocus, { immediate: true });

// ---- diff pane ----
const focusItem = computed(() => (view.focus ? itemByPath.value.get(view.focus) ?? null : null));
const curDiff = ref<DiffFile | null>(null);
const mode = computed<"split" | "inline">(() => (narrow.value || focusItem.value?.cat === "added" ? "inline" : (view.diffMode ?? "split")));
const showSeg = computed(
  () => !!focusItem.value && !["untracked", "missing", "conflict"].includes(focusItem.value.cat) && !!curDiff.value && !curDiff.value.binary && curDiff.value.too_large == null,
);
const focusStat = computed(() => (focusItem.value ? snap.value?.stats[focusItem.value.s.path] ?? null : null));
const baseLabel = computed(() => (snap.value?.revision != null ? `基准 r${snap.value.revision}` : "基准"));
const focusRow = computed(() => (focusItem.value ? rowView(focusItem.value) : null));
const conflictCard = computed(() => {
  if (focusItem.value?.cat !== "conflict") return null;
  const k = focusItem.value.s.conflict_kind ?? focusItem.value.s.conflict_kinds?.[0] ?? "text";
  const d = cf.get(path.value, focusItem.value.s.path)?.detail;
  const kind = d?.kind ?? k;
  return { title: kind === "tree" ? "树冲突：服务器和本地对这个路径的改动互相冲突" : kind === "property" ? "属性冲突" : kind === "binary" ? "二进制冲突" : "文本冲突" };
});
// A live-refresh delta reloads the open diff only when it touched that file; any other change reloads it.
watch(snap, (s) => {
  if (s?.touched && !(view.focus && s.touched.includes(view.focus))) return;
  view.stamp++;
});
watch(() => view.focus, () => (curDiff.value = null));
const dirLabel = (d: string) => (d ? `\u200E${d}\u200E` : "工作副本根目录");

function goConflict(file: string) {
  view.focus = file;
  view.selected = [file];
  view.anchor = file;
  void router.push({ name: "conflict", query: { file } });
}
function goHistory(file: string, blame = false) {
  void router.push({ name: "history", query: blame ? { path: file, blame: "1" } : { path: file } });
}

// ---- actions ----
const canRefresh = computed(() => !firstLoad.value && !updating.value && working.value === "");
const hasError = computed(() => !!error.value);
function refresh() {
  if (path.value) void wc.refresh(path.value);
  if (path.value && allTab.value) void files.refreshAll(path.value);
}

const selectedItems = computed(() => view.selected.map((p) => itemByPath.value.get(p)).filter((i): i is Item => !!i));
const revertable = computed(() => selectedItems.value.filter((i) => i.cat !== "untracked"));
const untrackedSel = computed(() => selectedItems.value.filter((i) => i.cat === "untracked"));

/** 快照没存好：操作没有执行，确认框里显示原因和「不存快照，仍要…」。 */
const snapErr = ref("");
watch(() => view.confirm, () => (snapErr.value = ""));

function askRevert(files: string[]) {
  if (!files.length || locked.value) return;
  view.confirm = { kind: "revert", files: withRevertedChildren(files), busy: false };
}
/** Added / deleted / replaced directories are reverted together with everything below them, so list those items too. */
function withRevertedChildren(files: string[]): string[] {
  const out = new Set(files);
  for (const p of files) {
    const from = itemByPath.value.get(p)?.s.moved_from;
    if (from) out.add(from);
  }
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
function askAdd(files: string[]) {
  if (!files.length || locked.value || refreshing.value) return;
  view.confirm = { kind: "add", files, busy: false };
}
function askCleanup() {
  if (locked.value) return;
  view.confirm = { kind: "cleanup", files: [], busy: false };
}

/** Rows fold away to the left (220ms, 30ms apart) before the list refreshes. */
async function foldAway(files: string[]) {
  const reduce = document.documentElement.classList.contains("rm");
  files.forEach((f, i) => window.setTimeout(() => (view.leaving = new Set([...view.leaving, f])), reduce ? 0 : i * 30));
  await new Promise((r) => window.setTimeout(r, reduce ? 120 : 240 + Math.min(files.length, 10) * 30));
  view.leaving = new Set();
}

async function confirmRun(skipSnapshot = false) {
  const c = view.confirm;
  if (!c) return;
  const wcPath = path.value;
  const n = c.files.length;
  c.busy = true;
  working.value = c.kind;
  snapErr.value = "";
  const spec = {
    revert: { task: `正在还原 ${n} 个文件`, side: "正在还原…", ok: `已还原 ${n} 个文件`, fail: "还原失败" },
    delete: { task: `正在删除 ${n} 个文件`, side: "正在删除…", ok: plat(`已将 ${n} 个文件移到回收站`), fail: "删除失败" },
    add: { task: `正在加入 ${n} 个文件`, side: "正在加入…", ok: `已加入 ${n} 个文件`, fail: "加入失败" },
    cleanup: { task: "正在清理工作副本", side: "正在清理…", ok: "清理完成", fail: "清理失败" },
  }[c.kind];
  const id = `ws-${c.kind}:${wcPath}`;
  pod.task({ id, wcPath, title: spec.task, sub: c.kind === "cleanup" ? "svn cleanup" : undefined, sideText: spec.side });
  let failed: string | null = null;
  let snapshotId: string | null = null;
  try {
    if (c.kind === "revert") snapshotId = (await svnRevert(wcPath, [...c.files], skipSnapshot === true)).snapshot_id;
    else if (c.kind === "delete") snapshotId = (await svnDeleteUnversioned(wcPath, [...c.files], skipSnapshot === true)).snapshot_id;
    else if (c.kind === "add") await svnAdd(wcPath, [...c.files]);
    else if (!(await wc.cleanup(wcPath))) failed = "";
  } catch (e) {
    const err = toCommandError(e);
    if (err.kind === "snapshot_failed") {
      // 操作没有执行：确认框留着，换成红条，按钮恢复可点
      pod.clear(id);
      snapErr.value = err.message;
      c.busy = false;
      working.value = "";
      return;
    }
    failed = err.message;
  }
  pod.clear(id);
  view.confirm = null;
  if (failed === null) {
    const kept = c.kind === "revert" || c.kind === "delete";
    let offered = false;
    if (kept && snapshotId) {
      const unsaved = c.kind === "delete" ? await tm.unsavedOf(wcPath, snapshotId) : 0;
      offered = tm.offerUndo(wcPath, snapshotId, spec.ok, unsaved ? `${unsaved} 个超过 50 MB，没有存快照` : undefined);
    }
    if (!offered) pod.result({ wcPath, tone: "ok", title: spec.ok, sub: c.kind === "add" ? "提交时会一起上传" : c.kind === "cleanup" ? "工作副本的锁已解除" : undefined });
    if (kept) {
      await foldAway(c.files);
      view.selected = [];
      view.focus = null;
      view.multiMode = false;
    }
  } else if (failed) {
    pod.result({ wcPath, tone: "err", title: spec.fail, sub: failed, persistent: true });
  }
  working.value = "";
  await wc.refresh(wcPath);
}
const confirmItems = computed(() => (view.confirm?.files ?? []).map((p) => itemByPath.value.get(p)).filter((i): i is Item => !!i));
const confirmTitle = computed(() => {
  const n = view.confirm?.files.length ?? 0;
  return view.confirm?.kind === "delete" ? `删除 ${n} 个未跟踪文件` : `还原 ${n} 个文件`;
});
const confirmDesc = computed(() =>
  view.confirm?.kind === "delete"
    ? plat("以下文件尚未加入版本控制，删除后会移到回收站，可以从回收站找回。")
    : `还原后将丢弃以下文件的本地修改并恢复到基准版本${snap.value?.revision != null ? ` r${snap.value.revision}` : ""}，未提交的改动将会丢失。`,
);
/** svn status 不带文件大小；mock 和以后的后端会在条目上带 size（字节），超过 50 MB 的文件不存快照。 */
const sizeOf = (i: Item) => (i.s as SvnStatus & { size?: number | null }).size ?? 0;
const bigItems = computed(() => (view.confirm?.kind === "delete" ? confirmItems.value.filter((i) => sizeOf(i) > MB50) : []));
const snapNote = computed<{ kind: "info" | "warn"; text: string } | null>(() => {
  const c = view.confirm;
  if (!c || (c.kind !== "revert" && c.kind !== "delete")) return null;
  const n = c.files.length;
  if (c.kind === "revert") return { kind: "info", text: `还原前会把${n === 1 ? "这个文件" : `这 ${n} 个文件`}的当前内容存为快照，之后可以在工作区顶栏「时光机」里恢复。` };
  const big = bigItems.value;
  if (!big.length) return { kind: "info", text: `删除前会把${n === 1 ? "这个文件" : `这 ${n} 个文件`}存为快照，之后可以在工作区顶栏「时光机」里恢复。` };
  const rest = n - big.length;
  const where = plat("只移到回收站");
  if (rest === 0) return { kind: "warn", text: `${n === 1 ? `${big[0].name} 有 ${formatSize(sizeOf(big[0]))}，` : "这些文件都"}超过单个文件 50 MB 的上限，不存快照，${where}。` };
  const head = big.length === 1 ? `${big[0].name} 有 ${formatSize(sizeOf(big[0]))}，超过单个文件 50 MB 的上限` : `有 ${big.length} 个文件超过单个文件 50 MB 的上限`;
  return { kind: "warn", text: `${head}，不存快照，${where}。其余 ${rest} 个文件会先存快照。` };
});
const skipLabel = computed(() => (snapErr.value ? (view.confirm?.kind === "delete" ? "不存快照，仍要删除" : "不存快照，仍要还原") : undefined));
const dangerOpen = computed(() => view.confirm?.kind === "revert" || view.confirm?.kind === "delete");

// ---- 时光机预览：当前文件小列表 ----
const previewItems = computed(() => allItems.value.filter((i) => i.cat !== "conflict").map((i) => ({ path: i.s.path, name: i.name, dir: i.dir, cls: BADGE[bk(i.s)], ch: BADGE_CH[bk(i.s)] })));
function pickFromPreview(p: string) {
  tm.exitPreview();
  view.selected = [p];
  view.focus = p;
  view.anchor = p;
}
onBeforeUnmount(() => tm.close());

// ---- menus (own small popup: items can be disabled / red / carry a second line) ----
interface MenuItem {
  label: string;
  sub?: string;
  icon?: Component;
  danger?: boolean;
  disabled?: boolean;
  head?: boolean;
  sep?: boolean;
  run?: (at: { x: number; y: number }) => void;
}
const menu = ref<{ x: number; y: number; right: boolean; w?: number; items: MenuItem[] } | null>(null);
const menuEl = ref<HTMLElement | null>(null);
const { more: menuMore, measure: measureMenu } = useMoreBelow(menuEl);
function closeMenu() {
  menu.value = null;
}
function onDocDown(e: MouseEvent) {
  if (menuEl.value && !menuEl.value.contains(e.target as Node)) closeMenu();
}
function onMenuKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.stopPropagation();
    closeMenu();
  }
}
watch(menu, async (m, old) => {
  if (m && !old) {
    pod.pushOverlay();
    document.addEventListener("mousedown", onDocDown, true);
    document.addEventListener("keydown", onMenuKey, true);
    window.addEventListener("blur", closeMenu);
    await nextTick();
    // keep it inside the window
    const el = menuEl.value;
    if (el && menu.value) {
      // not getBoundingClientRect: the entering menu is still scaled down
      menu.value = { ...menu.value, x: Math.max(8, Math.min(menu.value.x, window.innerWidth - el.offsetWidth - 8)), y: Math.max(8, Math.min(menu.value.y, window.innerHeight - el.offsetHeight - 8)) };
      el.scrollTop = 0;
      measureMenu();
    }
  } else if (!m && old) {
    pod.popOverlay();
    document.removeEventListener("mousedown", onDocDown, true);
    document.removeEventListener("keydown", onMenuKey, true);
    window.removeEventListener("blur", closeMenu);
  }
});
onBeforeUnmount(() => {
  if (menu.value) pod.popOverlay();
  document.removeEventListener("mousedown", onDocDown, true);
  document.removeEventListener("keydown", onMenuKey, true);
  window.removeEventListener("blur", closeMenu);
});
function runMenu(it: MenuItem) {
  if (it.disabled || it.head || it.sep) return;
  const at = { x: menu.value?.x ?? 0, y: menu.value?.y ?? 0 };
  closeMenu();
  it.run?.(at);
}

/** Absolute path of a changed item: the working copy path plus the relative path, with the working copy's own separator. */
function absPath(rel: string): string {
  const root = path.value.replace(/[/\\]+$/, "");
  const sep = root.includes("\\") && !root.includes("/") ? "\\" : "/";
  const tail = rel === "." || rel === "" ? "" : sep + rel.split(/[/\\]/).join(sep);
  return root + tail;
}
const revealItem = (rel: string): MenuItem => ({ label: `在${fileManagerName()}中显示`, icon: FolderOpen, run: () => void revealInFolder(absPath(rel)) });

/** 快速查看（空格）：列表里的文件依次排开，↑ ↓ 换文件。 */
function qlList(): { items: QlItem[]; index: number } {
  const byPath = new Map(allItems.value.map((i) => [i.s.path, i]));
  const items: QlItem[] = [];
  for (const p of fileOrder.value) {
    const it = byPath.get(p);
    if (!it || it.s.kind === "dir") continue;
    items.push({ id: p, name: it.name, local: absPath(p), source: it.cat === "untracked" || it.cat === "added" ? "工作副本，还没入库" : "工作副本" });
  }
  const at = items.findIndex((x) => x.id === view.focus);
  return { items, index: Math.max(0, at) };
}
function quickLook(item?: Item) {
  const { items, index } = qlList();
  if (item) {
    const i = items.findIndex((x) => x.id === item.s.path);
    if (i >= 0) return void extras.quickLookOpen(items, i);
  }
  void extras.quickLookOpen(items, index);
}
const quickLookItem = (item: Item): MenuItem => ({ label: "快速查看", sub: "空格", icon: Eye, disabled: item.s.kind === "dir", run: () => quickLook(item) });
const openStore = useOpenFileStore();
/** "用默认程序打开": none for folders; disabled, with the reason, for a file that is not on disk. */
function openEntries(list: Item[]): MenuItem[] {
  const files = list.filter((i) => i.s.kind !== "dir");
  if (!files.length) return [];
  const gone = (i: Item) => i.cat === "missing" || i.s.status_code === "missing" || i.s.status_code === "deleted";
  const there = files.filter((i) => !gone(i));
  const why = files[0].s.status_code === "deleted" ? "这个文件已经删除" : "磁盘上没有它";
  const label = list.length > 1 ? `用默认程序打开 ${there.length || files.length} 个文件` : "用默认程序打开";
  const run = () => void openStore.open(there.map((i) => ({ name: i.name, local: absPath(i.s.path) })));
  return [{ label, icon: ExternalLink, disabled: !there.length, sub: there.length ? undefined : why, run }];
}
const terminalItem = (rel: string): MenuItem => ({ label: "在终端中打开所在目录", icon: Terminal, run: () => void extras.openInTerminal(absPath(rel), path.value) });

const SEP: MenuItem = { label: "", sep: true };
/** 「贮藏…」：文件右键菜单里第一个分隔之后的一组（分组改到提交页管理）。 */
function groupMenuItems(items: Item[]): MenuItem[] {
  const out: MenuItem[] = [];
  const stashable = items.filter((i) => i.cat === "modified" || i.cat === "added");
  if (stashable.length) {
    out.push({
      label: items.length > 1 ? `贮藏 ${stashable.length} 个文件…` : "贮藏…",
      icon: Package,
      run: () => st.openDialog({ scope: "sel", ids: stashable.map((i) => i.s.path) }),
    });
  }
  return out;
}
function menuFor(item: Item): MenuItem[] {
  const sel = selectedItems.value;
  if (sel.length >= 2 && sel.some((i) => i.s.path === item.s.path)) {
    const out: MenuItem[] = [];
    const rev = sel.filter((i) => i.cat !== "untracked");
    const unt = sel.filter((i) => i.cat === "untracked");
    if (rev.length) out.push({ label: `还原 ${rev.length} 个文件`, icon: Undo2, run: () => askRevert(rev.map((i) => i.s.path)) });
    if (unt.length) {
      out.push({ label: `加入 ${unt.length} 个文件`, icon: Plus, run: () => askAdd(unt.map((i) => i.s.path)) });
      out.push({ label: `删除 ${unt.length} 个（移到${trashName()}）`, icon: Trash2, danger: true, run: () => askDelete(unt.map((i) => i.s.path)) });
    }
    const tracked = sel.filter((i) => i.cat !== "untracked" && i.cat !== "added");
    if (tracked.length >= 2) out.push(SEP, { label: "在时间线里比较", sub: `${tracked.length} 个文件的历史放在一起看`, icon: GitCompareArrows, run: () => tls.compare(path.value, tracked.map((i) => i.s.path)) });
    const openers = openEntries(sel);
    return [...out, ...(openers.length ? [SEP, ...openers] : []), SEP, ...groupMenuItems(sel)];
  }
  const p = item.s.path;
  const grp = groupMenuItems([item]);
  const pair = pairByPath.value.get(p);
  const showAll: MenuItem = { label: "在全部文件中显示", icon: FolderOpen, run: () => void files.showInAll(path.value, p) };
  const fix: MenuItem[] = pair ? [{ label: "按改名修复（svn move）", icon: FilePenLine, run: () => void files.fixRename(path.value, pair.missing, pair.untracked) }, SEP] : [];
  if (item.cat === "untracked") {
    return [
      ...fix,
      showAll,
      { label: "加入", icon: Plus, run: () => askAdd([p]) },
      { label: `删除（移到${trashName()}）`, icon: Trash2, danger: true, run: () => askDelete([p]) },
      SEP,
      ...grp,
      SEP,
      ...openEntries([item]),
      quickLookItem(item),
      revealItem(p),
      terminalItem(p),
    ];
  }
  if (item.cat === "conflict") {
    return [
      showAll,
      { label: "解决冲突", icon: GitMerge, run: () => goConflict(p) },
      SEP,
      ...grp,
      SEP,
      { label: "查看此文件的历史", icon: History, run: () => goHistory(p) },
      ...openEntries([item]),
      quickLookItem(item),
      revealItem(p),
      terminalItem(p),
    ];
  }
  return [
    ...fix,
    showAll,
    { label: "还原", icon: Undo2, run: () => askRevert([p]) },
    ...(item.cat === "modified" || item.cat === "added" ? [{ label: "保存为补丁…", icon: FileDown, run: () => savePatchOf([p]) } as MenuItem] : []),
    SEP,
    ...grp,
    SEP,
    { label: "查看此文件的历史", icon: History, disabled: item.cat === "added", run: () => goHistory(p) },
    { label: "逐行追溯", icon: FileSearch, disabled: item.cat === "added", run: () => goHistory(p, true) },
    SEP,
    ...openEntries([item]),
    quickLookItem(item),
    revealItem(p),
    terminalItem(p),
  ];
}
function openRowMenu(item: Item, x: number, y: number) {
  if (locked.value) return;
  const items = menuFor(item);
  if (items.length) menu.value = { x, y, right: false, items };
}
function onRowMenu(e: MouseEvent, item: Item) {
  if (locked.value) return;
  e.preventDefault();
  // Right-clicking a row outside the selection selects just that row; inside a multi-selection it keeps it.
  if (!view.selected.includes(item.s.path)) {
    view.selected = [item.s.path];
    view.focus = item.s.path;
    view.anchor = item.s.path;
    view.multiMode = false;
  }
  openRowMenu(item, e.clientX, e.clientY);
}
const wsName = computed(() => ws.current?.name ?? "工作副本");
function savePatchOf(files: string[]) {
  const rev = snap.value?.revision;
  const one = files.length === 1 ? files[0].split("/").pop() : "";
  void pt.openSave({
    kind: "wc",
    source: files.length ? { targets: files } : {},
    desc: "把这些文件的本地改动写成一个补丁文件，可以发给别人，或者以后用「应用补丁」打回来。工作副本不会有变化。",
    defaultName: one ? `${one}-本地改动.patch` : `${wsName.value}${rev != null ? `-r${rev}` : ""}-本地改动.patch`,
  });
}
async function browseInRepo() {
  const b = await rp.openForWorkspace(path.value);
  if (b) void router.push("/repo");
}
function openMore(e: MouseEvent) {
  const anchor = e.currentTarget as HTMLElement;
  const r = anchor.getBoundingClientRect();
  if (menu.value) return closeMenu();
  menu.value = {
    x: r.right - 244,
    y: r.bottom + 6,
    right: true,
    items: [
      { label: "在仓库里浏览", sub: `打开 ${ws.list.find((x) => x.path === path.value)?.name ?? ""}，停在 ${br.cur.name}`, icon: FolderTree, run: () => void browseInRepo() },
      SEP,
      { label: "切换分支或标签…", sub: "⌘B", icon: GitBranch, run: () => br.openMenu(anchor) },
      { label: "新建分支或标签…", icon: GitBranchPlus, run: () => br.openNew("branch") },
      { label: `合并到 ${br.cur.name}…`, icon: Merge, run: () => void mg.openPanel() },
      SEP,
      { label: "贮藏改动…", sub: "先放一放，工作副本回到干净的样子", icon: Package, run: () => st.openDialog() },
      SEP,
      { label: "应用补丁…", sub: "先预览再打，也能把文件拖进窗口", icon: FileInput, run: () => void pt.openApply() },
      { label: "把本地改动保存为补丁…", sub: "svn diff，写成 .patch 文件", icon: FileDown, disabled: allItems.value.filter((i) => i.cat === "modified" || i.cat === "added").length === 0, run: () => savePatchOf([]) },
      SEP,
      { label: "清理（cleanup）", sub: "解除中断留下的锁", icon: RotateCcw, run: askCleanup },
      { label: `在${fileManagerName()}中显示`, icon: FolderOpen, run: () => void revealInFolder(path.value) },
      { label: "在终端中打开", icon: Terminal, run: () => void extras.openInTerminal(path.value, path.value) },
      { label: "命令记录", sub: "这个工作副本运行过的 svn 命令", icon: ScrollText, run: () => (cmdlog.openFor({ wc: path.value }), void router.push("/log")) },
      { label: "服务器地址变了…", sub: "服务器换了域名、协议或端口", icon: Server, run: () => rl.open() },
      { label: "复制工作副本路径", icon: Copy, run: () => void copyText(path.value) },
    ],
  };
}

function rowExtra(p: string): string[] {
  const out: string[] = [];
  if (view.leaving.has(p)) out.push("gone");
  if (extras.ql.mark === p) out.push("ql-on");
  const m = tm.marks[p];
  if (m) out.push(m.fading ? "back-fade" : "back");
  return out;
}
// ---- lifecycle ----
function onFocus() {
  // With live refresh on, the file watcher keeps the list current.
  if (settings.autoRefresh) return;
  if (path.value && !locked.value && phase.value === "idle" && !view.confirm) void wc.refresh(path.value, { quiet: true });
}
onMounted(() => window.addEventListener("focus", onFocus));
onBeforeUnmount(() => window.removeEventListener("focus", onFocus));
watch(
  path,
  (p, old) => {
    if (old && p !== old) view.reset();
    if (p) void wc.refresh(p);
  },
  { immediate: true },
);
// 首次加载：状态舱写「正在读取工作副本状态」
watch(
  [firstLoad, path],
  ([first, p], [, oldP]) => {
    if (oldP) pod.clear(`ws-status:${oldP}`);
    if (first && p) pod.task({ id: `ws-status:${p}`, wcPath: p, title: "正在读取工作副本状态", sub: "svn status" });
    else if (p) pod.clear(`ws-status:${p}`);
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  if (path.value) pod.clear(`ws-status:${path.value}`);
});

const SK_ROWS = [
  [112, 70], [84, 52], [128, 80], [96, 60], [70, 44],
];

// ---- the two views: changes / all files ----
const changedN = computed(() => allItems.value.length);
const ticking = ref(false);
watch(changedN, () => {
  ticking.value = false;
  void nextTick(() => (ticking.value = true));
});
const viewAnim = ref("");
function setTabView(t: "changes" | "all") {
  if (!path.value || tab.value === t) return;
  viewAnim.value = t === "all" ? "vin-r" : "vin-l";
  files.setTab(path.value, t);
  window.setTimeout(() => (viewAnim.value = ""), 260);
}
const vsegEl = ref<HTMLElement | null>(null);
const vsegReady = ref(false);
const knobStyle = ref<Record<string, string>>({});
function placeKnob() {
  const el = vsegEl.value;
  const on = el?.querySelector<HTMLElement>("button.on");
  if (!el || !on) return;
  knobStyle.value = { left: `${on.offsetLeft}px`, width: `${on.offsetWidth}px` };
  vsegReady.value = true;
}
watch([tab, changedN, path, narrow], () => void nextTick(placeKnob), { flush: "post" });
onMounted(() => void nextTick(placeKnob));
/** 干净状态的「查看全部文件」：「只看有改动」开着的话先关掉，否则那边还是空的。 */
function viewAllFiles() {
  files.setPref(path.value, "onlyChanged", false);
  setTabView("all");
}
async function fixAllPairs() {
  for (const c of [...pairList.value]) await files.fixRename(path.value, c.missing, c.untracked);
}
</script>

<template>
  <header class="ws-bar">
    <h1>工作区</h1>
    <div v-if="path && !fmtIssue" ref="vsegEl" :class="['vseg', { ready: vsegReady }]" role="tablist" aria-label="视图">
      <span class="knob" :style="knobStyle" />
      <button type="button" role="tab" :aria-selected="!allTab" :class="{ on: !allTab }" @click="setTabView('changes')">改动<span :class="['n', { tick: ticking }]"><Skeleton v-if="firstLoad" :w="14" :h="9" /><span v-else :key="changedN">{{ changedN }}</span></span></button>
      <button type="button" role="tab" :aria-selected="allTab" :class="{ on: allTab }" @click="setTabView('all')">全部文件</button>
    </div>
    <span v-if="!narrow || fmtIssue" class="ws-sub trunc" :title="path">{{ path }}</span>
    <span class="ws-sp" />
    <label v-if="!fmtIssue" :class="['field-in', 'ws-search', { filled: searchModel }]">
      <Search class="ic sm" aria-hidden="true" />
      <input v-model="searchModel" type="text" :placeholder="allTab ? '按文件名查找' : '搜索文件名或路径'" :disabled="!allTab && (firstLoad || hasError)" />
      <button v-if="searchModel" type="button" class="ws-clr" aria-label="清除搜索" @click="searchModel = ''"><X class="ic xs" /></button>
    </label>
    <Btn v-if="!fmtIssue" id="st-btn" variant="glass" :icon="narrow && !st.count" :on="tm.open && tm.tab === 'stash'" title="贮藏" :disabled="firstLoad || hasError" :aria-label="st.count ? `贮藏，${st.count} 条` : '贮藏'" :aria-pressed="tm.open && tm.tab === 'stash'" @click="st.toggleTab('stash')"><Package class="ic" /><template v-if="!narrow">贮藏</template><span v-if="st.count" class="bn">{{ st.count }}</span></Btn>
    <Btn v-if="!fmtIssue" variant="glass" :icon="narrow" :on="tm.open && tm.tab === 'tm'" data-tm-button :title="narrow ? '时光机' : undefined" :disabled="tm.busy === 'undo'" :aria-pressed="tm.open && tm.tab === 'tm'" @click="st.toggleTab('tm')"><ArchiveRestore class="ic" /><template v-if="!narrow">时光机</template></Btn>
    <Btn v-if="!fmtIssue" variant="glass" :loading="refreshing" :disabled="!canRefresh" :title="refreshing ? '刷新中' : '刷新'" @click="refresh">
      <RefreshCw v-if="!refreshing" class="ic" /><template v-if="refreshing && !narrow">刷新中</template>
    </Btn>
    <Btn v-if="!fmtIssue" variant="glass" icon title="更多" :on="!!menu && menu.right" :disabled="firstLoad" @click="openMore"><Ellipsis /></Btn>
  </header>

  <div :class="['ws-canvas', viewAnim]" :key="undefined">
    <WcFormatCard v-if="fmtIssue" :path="path" :narrow="narrow" />

    <!-- 时光机预览（过去时） -->
    <TmPreview v-else-if="tm.previewing && !firstLoad" :items="previewItems" :mode="mode" :base-label="baseLabel" @pick="pickFromPreview" />
    <StashPreview v-else-if="st.previewing && !firstLoad" :items="previewItems" :mode="mode" @pick="pickFromPreview" />

    <FilesView v-else-if="allTab && !firstLoad" />

    <!-- 首次加载：骨架（行高、列位置和加载完成后的列表一一对应） -->
    <template v-else-if="firstLoad">
      <section class="paper ws-list" aria-busy="true">
        <div class="ws-lh">
          <div class="lh-top"><Skeleton shape="pill" :w="117" :h="28" /></div>
          <div class="ws-chips"><Skeleton v-for="w in [53, 51, 53, 51, 58]" :key="w + ''" :w="w" :h="26" shape="pill" class="ws-sk-chip" /></div>
        </div>
        <div class="ws-scroll">
          <template v-for="g in 2" :key="g">
            <div class="ws-grp"><Skeleton class="soft" :w="14" :h="14" /><Skeleton :w="g === 1 ? 44 : 52" /></div>
            <div v-for="(r, ri) in SK_ROWS.slice(0, g === 1 ? 3 : 5)" :key="ri" class="ws-row">
              <Skeleton shape="sq" /><Skeleton :w="r[0]" :h="12" /><Skeleton :w="r[1]" class="soft ws-sk-end" />
            </div>
          </template>
        </div>
      </section>
      <section class="paper ws-diff" aria-busy="true">
        <div class="ws-dh">
          <Skeleton shape="sq" />
          <div class="ws-dt"><div class="ws-sk-fn"><Skeleton :w="190" :h="13" /></div><div class="ws-sk-fp"><Skeleton class="soft" :w="260" :h="9" /></div></div>
          <Skeleton shape="pill" :w="97" :h="28" /><Skeleton shape="pill" :w="64" :h="26" /><Skeleton shape="pill" :w="26" :h="26" />
        </div>
        <DiffSkeleton mode="split" :rows="22" />
      </section>
    </template>

    <!-- 读取失败 -->
    <section v-else-if="error" class="paper ws-full">
      <ErrorState
        v-if="error.kind === 'empty_output'"
        title="未获取到 SVN 输出"
        desc="svn 命令已成功退出，但没有任何输出。这可能是终端加密或防泄漏软件拦截导致，请联系管理员把 OpenSvn 加入白名单后重试。"
        detail="执行命令：svn status --xml --non-interactive
退出码：0，标准输出为空（0 字节）"
        detail-label="诊断信息"
        tone="warn"
      >
        <template #icon><TriangleAlert /></template>
        <Btn variant="out" :loading="phase !== 'idle'" @click="refresh">重试</Btn>
      </ErrorState>
      <ErrorState
        v-else
        title="读取工作副本状态失败"
        :desc="error.kind === 'locked' ? '工作副本当前处于锁定状态，可能是上次操作被中断导致。先执行清理再重试。' : error.kind === 'not_working_copy' ? '这个目录不是有效的工作副本。' : ''"
        :detail="error.message"
      >
        <Btn v-if="error.kind === 'locked'" variant="primary" @click="askCleanup"><RotateCcw class="ic sm" />清理（cleanup）</Btn>
        <Btn variant="out" :loading="phase !== 'idle'" @click="refresh">重试</Btn>
      </ErrorState>
    </section>

    <!-- 干净 -->
    <section v-else-if="allItems.length === 0" class="paper ws-full">
      <EmptyState title="工作副本是干净的" desc="没有未提交的修改、新增或冲突文件。这里只显示改动过的文件。" tone="ok">
        <template #icon><CircleCheck /></template>
        <template v-if="snap?.revision != null" #meta><span class="tag neu mono">当前版本 r{{ snap.revision }}</span></template>
        <Btn variant="out" @click="viewAllFiles"><FolderOpen class="ic sm" />查看全部文件</Btn>
        <Btn variant="out" @click="router.push('/history')"><History class="ic sm" />查看历史</Btn>
      </EmptyState>
    </section>

    <!-- 列表 + 差异 -->
    <template v-else>
      <section :class="['paper', 'ws-list', { locked: working === 'cleanup' }]">
        <MergeRibbon />
        <div class="ws-lh">
          <div v-if="multi" class="ws-ctx">
            <span>已选 {{ view.selected.length }} 个</span><span class="ws-sp" />
            <Btn v-if="selectedItems.some((i) => i.cat === 'modified' || i.cat === 'added')" size="xs" title="贮藏" :disabled="locked" @click="st.openDialog({ scope: 'sel', ids: [...view.selected] })"><Package /><span class="wide">贮藏</span></Btn>
            <Btn v-if="selectedItems.some((i) => i.cat === 'modified' || i.cat === 'added')" size="xs" title="保存为补丁" :disabled="locked" @click="savePatchOf(selectedItems.filter((i) => i.cat === 'modified' || i.cat === 'added').map((i) => i.s.path))"><FileDown /><span class="wide">补丁</span></Btn>
            <Btn v-if="revertable.length" size="xs" title="还原" :disabled="locked" @click="askRevert(revertable.map((i) => i.s.path))"><Undo2 /><span class="wide">还原</span></Btn>
            <template v-if="untrackedSel.length">
              <Btn size="xs" :disabled="locked" @click="askAdd(untrackedSel.map((i) => i.s.path))"><Plus />加入</Btn>
              <Btn size="xs" :disabled="locked" @click="askDelete(untrackedSel.map((i) => i.s.path))"><Trash2 />删除</Btn>
            </template>
            <Btn size="xs" icon title="取消选择" @click="clearMulti"><X /></Btn>
          </div>
          <template v-else>
            <div class="ws-chips">
              <Chip :active="view.filter === 'all'" :count="searched.length" @click="view.filter = 'all'">全部</Chip>
              <Chip v-for="c in chipCats" :key="c" :active="view.filter === c" :tone="c === 'conflict' ? 'conflict' : undefined" :count="counts[c]" @click="view.filter = view.filter === c ? 'all' : c">{{ CAT_LABEL[c] }}</Chip>
            </div>
          </template>
        </div>
        <div v-if="pairList.length" class="pairban">
          <FilePenLine class="ic" />
          <div class="pb-t"><b>{{ pairList.length }} 处可能是在{{ fileManagerName() }}里改的名</b>
            <span v-for="c in pairList.slice(0, 2)" :key="c.missing" class="mono pb-r">{{ splitPath(c.missing).name }} → {{ splitPath(c.untracked).name }}</span>
            <span v-if="pairList.length > 2" class="pb-r">等</span>
          </div>
          <Btn variant="ton" size="xs" :disabled="locked" @click="fixAllPairs">按改名修复</Btn>
        </div>
        <div v-if="refreshing" class="ws-thin"><i /></div>
        <div ref="listEl" class="ws-scroll" tabindex="0" role="listbox" aria-label="改动的文件" aria-multiselectable="true" @scroll.passive="onListScroll" @keydown="onKey">
          <div v-if="shown.length === 0" class="ws-none">
            <template v-if="view.search.trim()">
              <div class="state-ic"><SearchX class="ic" /></div>
              <h3 class="state-title">没有匹配「{{ view.search.trim() }}」的文件</h3>
              <p class="state-desc">只搜当前工作副本的改动，按文件名和路径匹配。</p>
              <Btn variant="out" size="sm" @click="view.search = ''">清除搜索</Btn>
            </template>
            <template v-else>
              <p class="state-desc">没有符合条件的文件</p>
              <Btn variant="out" size="sm" @click="view.filter = 'all'">清除筛选</Btn>
            </template>
          </div>
          <template v-else>
            <div class="ws-vh" :style="{ height: total + 'px' }">
              <div class="ws-vr" :style="{ transform: `translateY(${range.top}px)` }">
                <template v-for="(r, i) in visibleRows" :key="range.start + i + (r.t === 'group' ? r.cat : r.item.s.path)">
                  <div v-if="r.t === 'group'" :class="['ws-grp', { fold: r.folded }]" role="button" tabindex="-1" :aria-expanded="!r.folded" @click="view.fold = { ...view.fold, [r.cat]: !r.folded }">
                    <ChevronDown class="ic chev" />{{ CAT_LABEL[r.cat] }}<span class="ct">{{ r.n }}</span>
                    <span v-if="r.cat === 'conflict'" class="act" @click.stop="goConflict(allItems.find((x) => x.cat === 'conflict')!.s.path)">去解决</span>
                    <span v-else-if="r.cat === 'untracked'" class="act" @click.stop="askDelete(shown.filter((x) => x.cat === 'untracked').map((x) => x.s.path))">删除全部</span>
                  </div>
                  <FileRow
                    v-else
                    :path="r.item.s.path"
                    :cat="r.item.cat"
                    :v="rowView(r.item)"
                    :badge="{ cls: BADGE[bk(r.item.s)], ch: BADGE_CH[bk(r.item.s)], label: BADGE_LABEL[bk(r.item.s)] }"
                    :stat="snap?.stats[r.item.s.path]"
                    :sel="selSet.has(r.item.s.path)"
                    :focus="view.focus === r.item.s.path"
                    :multi="multi"
                    :group="r.item.s.changelist"
                    :extra="rowExtra(r.item.s.path)"
                    @click="pick($event, r.item.s.path)"
                    @contextmenu="onRowMenu($event, r.item)"
                    @check="toggleCheck(r.item.s.path, true)"
                  />
                </template>
              </div>
            </div>
            <div v-if="moreN > 0" class="ws-more">还有 {{ moreN }} 个，向下滚动继续加载</div>
            <div v-else class="ws-pad" />
          </template>
        </div>
      </section>

      <section :class="['paper', 'ws-diff', { locked: working === 'cleanup' }]">
        <template v-if="focusItem && focusRow">
          <div class="ws-dh">
            <span :class="['badge', BADGE[bk(focusItem.s)]]" :aria-label="BADGE_LABEL[bk(focusItem.s)]">{{ BADGE_CH[bk(focusItem.s)] }}</span>
            <div class="ws-dt">
              <div class="fn trunc">{{ focusRow.name }}<span v-if="curDiff?.too_large != null" class="tag neu ws-sz">{{ (curDiff.too_large / 1024 / 1024).toFixed(1) }} MB</span></div>
              <div class="fp trunc" :title="focusItem.s.path">{{ dirLabel(focusItem.dir) }}</div>
            </div>
            <FileStat v-if="focusItem.cat !== 'untracked' && focusItem.cat !== 'conflict'" :stat="focusStat" />
            <Seg
              v-if="showSeg"
              :options="[{ value: 'split', label: '并排', disabled: narrow, title: narrow ? '窗口太窄，960 宽时只用行内' : '' }, { value: 'inline', label: '行内' }]"
              :model-value="mode"
              @update:model-value="view.diffMode = $event"
            />
            <DiffTools v-if="showSeg" :ext="focusItem.cat === 'modified' ? { wcPath: path, file: focusItem.s.path } : null" />
            <template v-if="focusItem.cat === 'conflict'">
              <Btn variant="ton" size="sm" @click="goConflict(focusItem.s.path)"><GitMerge class="ic sm" />解决冲突</Btn>
            </template>
            <template v-else-if="focusItem.cat === 'untracked'">
              <Btn variant="out" size="sm" :disabled="locked" @click="askAdd([focusItem.s.path])"><Plus class="ic sm" />加入</Btn>
              <Btn variant="out" size="sm" class="red-t" :disabled="locked" @click="askDelete([focusItem.s.path])"><Trash2 class="ic sm" />删除</Btn>
            </template>
            <Btn v-else variant="out" size="sm" :disabled="locked" @click="askRevert([focusItem.s.path])"><Undo2 class="ic sm" />还原</Btn>
            <Btn variant="out" size="sm" icon :disabled="focusItem.cat === 'untracked' || focusItem.cat === 'added'" title="查看此文件的历史" @click="goHistory(focusItem.s.path)"><History /></Btn>
          </div>
          <div v-if="mg.recordOf(path) && (focusItem.s.path === '.' || focusItem.s.path === '')" class="mi-note">
            <Info class="ic" /><span>这是 svn 记录合并历史用的属性（svn:mergeinfo），下次合并时 svn 靠它知道哪些版本已经合并过。它会随这次合并一起提交，一般不用动。</span>
          </div>
          <PatchRejNote v-if="pt.rejectOf(path, focusItem.s.path)" :wc-path="path" :file="focusItem.s.path" />
          <DiffPanel
            :path="path"
            :file="focusItem.s.path"
            :mode="mode"
            :stamp="view.stamp"
            :untracked="focusItem.cat === 'untracked'"
            :missing="focusItem.cat === 'missing'"
            :conflict="conflictCard"
            :base-label="baseLabel"
            :hunk="focusItem.cat === 'modified' && focusItem.s.status_code === 'modified'"
            :base-rev="snap?.revision ?? null"
            @loaded="curDiff = $event"
            @resolve="goConflict(focusItem.s.path)"
          />
        </template>
        <div v-else class="state-box compact"><p class="state-desc">选择一个文件查看差异</p></div>
      </section>
    </template>

    <TmDrawer />
  </div>

  <!-- 菜单 -->
  <Teleport to="body">
    <Transition name="pop">
      <div v-if="menu" ref="menuEl" :class="['menu-pop', 'ctx-menu', 'ws-menu', 'cm', { right: menu.right }]" role="menu" @scroll="measureMenu" :style="{ left: menu.x + 'px', top: menu.y + 'px', ...(menu.w ? { width: menu.w + 'px' } : {}) }" @contextmenu.prevent>
        <template v-for="(it, i) in menu.items" :key="i">
          <div v-if="it.sep" class="m-sep" role="separator" />
          <button v-else type="button" :class="['side-menu-item', { red: it.danger }]" role="menuitem" :disabled="it.disabled" @click="runMenu(it)">
            <component :is="it.icon" v-if="it.icon" class="ic" />
            <span class="m-t">{{ it.label }}<span v-if="it.sub" class="m-s">{{ it.sub }}</span></span>
          </button>
        </template>
        <div v-if="menuMore" class="cm-more" aria-hidden="true"><ChevronDown class="ic sm" /></div>
      </div>
    </Transition>
  </Teleport>

  <StashDialog />

  <!-- 还原 / 删除未跟踪：确认 -->
  <ConfirmDialog
    :open="dangerOpen"
    :title="confirmTitle"
    :desc="confirmDesc"
    :icon="view.confirm?.kind === 'delete' ? Trash2 : Undo2"
    :confirm-label="snapErr ? '重试' : view.confirm?.kind === 'delete' ? plat('移到回收站') : '还原'"
    :busy="view.confirm?.busy"
    :skip-label="skipLabel"
    @confirm="confirmRun(false)"
    @skip="confirmRun(true)"
    @close="view.confirm = null"
  >
    <div v-for="i in confirmItems" :key="i.s.path" class="mfile">
      <span :class="['badge', BADGE[bk(i.s)]]">{{ BADGE_CH[bk(i.s)] }}</span>
      <div class="mfile-info"><span class="mfile-name trunc">{{ i.name }}</span><span class="mfile-dir mono trunc">{{ i.dir || "工作副本根目录" }}</span></div>
      <span v-if="sizeOf(i) > MB50" class="tag mod sm">{{ formatSize(sizeOf(i)) }}，不存快照</span>
      <FileStat v-else :stat="snap?.stats[i.s.path]" />
    </div>
    <template #note>
      <SnapNote v-if="snapErr" kind="red"><b>快照没有存好，这次操作没有执行。</b><span class="mono tm-err-raw">{{ snapErr }}</span></SnapNote>
      <SnapNote v-else-if="snapNote" :kind="snapNote.kind">{{ snapNote.text }}</SnapNote>
    </template>
  </ConfirmDialog>

  <!-- 更新失败：原因 -->
  <Dialog :open="!!wc.updateFail?.open && wc.updateFail.path === path" title="更新失败" :icon="TriangleAlert" danger :split="unreach" @close="wc.updateFail!.open = false">
    <p class="dlg-desc" style="margin: 0">没有更新成功，下面是 svn 的输出。</p>
    <pre class="state-code selectable">{{ wc.updateFail?.message }}</pre>
    <div v-if="unreach" class="note info"><Info class="ic" /><span>如果服务器换了地址（比如域名或端口变了），可以把工作副本改成新地址，不用重新检出。</span></div>
    <template #footer>
      <Btn v-if="unreach" variant="ghost" @click="wc.updateFail!.open = false; rl.open()">服务器地址变了…</Btn>
      <Btn variant="out" @click="wc.updateFail!.open = false">关闭</Btn>
      <Btn variant="primary" @click="wc.updateFail!.open = false; wc.runUpdate(path)">重试</Btn>
    </template>
  </Dialog>

  <!-- 加入：确认 -->
  <Dialog :open="view.confirm?.kind === 'add'" :title="`加入 ${view.confirm?.files.length ?? 0} 个文件`" size="sm" :icon="Plus" :closable="!view.confirm?.busy" @close="view.confirm = null">
    <p class="dlg-desc" style="margin: 0">加入版本控制后，它们会出现在提交里，提交时一起上传到服务器。</p>
    <div class="dlg-files" style="margin: 0">
      <div v-for="i in confirmItems" :key="i.s.path" class="mfile">
        <span :class="['badge', BADGE[bk(i.s)]]">{{ BADGE_CH[bk(i.s)] }}</span>
        <div class="mfile-info"><span class="mfile-name trunc">{{ i.name }}</span><span class="mfile-dir mono trunc">{{ i.dir || "工作副本根目录" }}</span></div>
      </div>
    </div>
    <div class="note" style="margin: 0"><span>加入不会改动文件内容，也不会立即上传。不想要了可以在工作区里还原。</span></div>
    <template #footer>
      <Btn variant="out" :disabled="view.confirm?.busy" @click="view.confirm = null">取消</Btn>
      <Btn variant="primary" :loading="view.confirm?.busy" @click="confirmRun(false)">加入</Btn>
    </template>
  </Dialog>

  <!-- 清理：确认 -->
  <Dialog :open="view.confirm?.kind === 'cleanup'" title="清理工作副本" size="sm" :icon="RotateCcw" :closable="!view.confirm?.busy" @close="view.confirm = null">
    <p class="dlg-desc" style="margin: 0">运行 svn cleanup：解除上次中断留下的锁，修复工作副本的内部记录。</p>
    <div class="ws-pathbox mono selectable">{{ path }}</div>
    <div class="note" style="margin: 0"><span>不会改动你的文件内容，也不会删除未跟踪的文件。工作副本较大时可能需要几十秒。</span></div>
    <template #footer>
      <Btn variant="out" :disabled="view.confirm?.busy" @click="view.confirm = null">取消</Btn>
      <Btn variant="primary" :loading="view.confirm?.busy" @click="confirmRun(false)">清理</Btn>
    </template>
  </Dialog>
</template>
