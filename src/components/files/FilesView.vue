<script setup lang="ts">
import { T } from "../../i18n/T";
import { t, listText } from "../../i18n";
import {
  ArrowLeftRight,
  ArrowUp,
  ChevronRight,
  ChevronsDownUp,
  CircleAlert,
  CircleCheck,
  Columns3,
  Copy,
  Eye,
  EyeOff,
  ExternalLink,
  FileDiff,
  FilePenLine,
  FolderInput,
  FolderOpen,
  FolderSearch,
  Folder,
  History,
  FileSearch,
  Link2,
  Lock,
  LockKeyhole,
  LoaderCircle,
  PanelBottom,
  Plus,
  RefreshCw,
  SearchX,
  SlidersHorizontal,
  Trash2,
  Undo2,
  GitMerge,
  Pencil,
  Info,
  CopyPlus,
  FolderDown,
  FolderTree,
  GitCompareArrows,
  Terminal,
} from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { DirItem } from "../../api/types";
import { useNarrow } from "../../composables/useNarrow";
import { platformName } from "../../platform";
import { useRouter } from "vue-router";
import { useRepoStore } from "../../stores/repo";
import { useFilesStore } from "../../stores/files";
import { useExtrasStore, type QlItem } from "../../stores/extras";
import { useTimelineStore } from "../../stores/timeline";
import { usePodStore } from "../../stores/pod";
import { useWcStore } from "../../stores/wc";
import { useWorkspaceStore } from "../../stores/workspace";
import { useOpenFileStore } from "../../stores/openFile";
import { fileManagerName, trashName } from "../../utils/conflict";
import { joinPath,
  checkName,
  COLS,
  extOf,
  fmtSize,
  fmtWhen,
  hlParts,
  isConflict,
  isGone,
  isIgnored,
  isUnversioned,
  itemChanged,
  kindOf,
  nameOf,
  parentOf,
  stemEnd,
  type ColDef,
  type ColKey,
} from "../../utils/files";
import Btn from "../ui/Btn.vue";
import Skeleton from "../ui/Skeleton.vue";
import Chip from "../ui/Chip.vue";
import FileDialogs from "./FileDialogs.vue";
import FilesMenu, { type FMenuItem } from "./FilesMenu.vue";
import Inspector from "./Inspector.vue";
import StatusCell from "./StatusCell.vue";
import { buildRows, countChanges, type InfoRow, type ItemRow, type Row } from "./fileRows";
import { useFileActions } from "./useFileActions";
import "../../styles/files.css";

const ws = useWorkspaceStore();
const wcs = useWcStore();
const files = useFilesStore();
const pod = usePodStore();
const narrow = useNarrow();

const wc = computed(() => ws.currentPath ?? "");
const extras = useExtrasStore();
const tls = useTimelineStore();
const fs = computed(() => files.of(wc.value));
const prefs = computed(() => files.prefs(wc.value));
const snap = computed(() => wcs.snap(wc.value));
const actions = useFileActions(() => wc.value);
const excludedN = computed(() => Object.values(fs.value.dirs).reduce((n, d) => n + (d.items?.filter((i) => i.status === "excluded").length ?? 0), 0));
const rp = useRepoStore();
const router = useRouter();
async function browseExcluded(p: string) {
  const b = await rp.openForWorkspace(wc.value);
  if (!b) return;
  await router.push("/repo");
  await rp.cd(joinPath(rp.dir, p));
}
const mac = computed(() => platformName.value !== "windows" && platformName.value !== "linux");
const ROW = 28;

// ---- data ----
const counts = computed(() => countChanges(snap.value?.items));
const built = computed(() =>
  buildRows(fs.value, {
    sortKey: prefs.value.sortKey,
    sortDir: prefs.value.sortDir,
    onlyChanged: prefs.value.onlyChanged,
    showIgnored: prefs.value.showIgnored,
    query: fs.value.search,
    count: (p) => (counts.value ? counts.value.total.get(p) ?? 0 : null),
  }),
);
const rows = computed<Row[]>(() => built.value.rows);
watch(
  () => built.value.need,
  (need) => need.forEach((d) => void files.loadDir(wc.value, d)),
  { immediate: true },
);
const itemRows = computed(() => rows.value.filter((r): r is ItemRow => r.t === "item"));
const searching = computed(() => fs.value.search.trim() !== "");
const rootState = computed(() => fs.value.dirs[""]);

watch(
  wc,
  (p) => {
    if (!p) return;
    void files.ensureRoot(p);
    void files.loadPairs(p);
  },
  { immediate: true },
);
// The status list changed (watching, an update, a revert): read the listings that disagree.
watch(
  () => snap.value?.items,
  (list) => {
    if (list && wc.value && !fs.value.refreshing) files.syncWith(wc.value, list);
  },
);
watch(
  () => [snap.value?.items.length, wc.value],
  () => {
    const hasBoth = snap.value?.items.some((s) => s.status === "missing") && snap.value?.items.some((s) => s.status === "unversioned");
    if (hasBoth) void files.loadPairs(wc.value);
    else fs.value.pairs = [];
  },
);
// A search reads the whole working copy once.
watch(
  () => fs.value.search,
  (q) => {
    if (scroller.value) scroller.value.scrollTop = 0;
    if (q.trim() && !fs.value.crawl.done && !fs.value.crawl.running) void files.crawlAll(wc.value);
  },
);

// ---- virtual window ----
const scroller = ref<HTMLElement | null>(null);
const scrollTop = ref(0);
const viewport = ref(480);
let ro: ResizeObserver | null = null;
function measure() {
  const el = scroller.value;
  if (!el) return;
  scrollTop.value = el.scrollTop;
  viewport.value = el.clientHeight || viewport.value;
}
onMounted(() => {
  measure();
  if (scroller.value && typeof ResizeObserver !== "undefined") {
    ro = new ResizeObserver(measure);
    ro.observe(scroller.value);
  }
});
onBeforeUnmount(() => ro?.disconnect());
const range = computed(() => {
  const n = rows.value.length;
  const start = Math.max(0, Math.floor(scrollTop.value / ROW) - 8);
  const end = Math.min(n, Math.ceil((scrollTop.value + viewport.value) / ROW) + 8);
  return { start, end };
});
const visible = computed(() => rows.value.slice(range.value.start, range.value.end).map((r, i) => ({ r, i: range.value.start + i })));
const totalH = computed(() => rows.value.length * ROW + (searching.value ? 56 : 12));
const indexOfPath = (p: string) => rows.value.findIndex((r) => r.t === "item" && r.item.path === p);
function scrollToIndex(i: number, center = false) {
  const el = scroller.value;
  if (!el || i < 0) return;
  const top = i * ROW;
  if (center) el.scrollTop = Math.max(0, top - el.clientHeight / 2 + ROW);
  else if (top < el.scrollTop) el.scrollTop = top;
  else if (top + ROW > el.scrollTop + el.clientHeight) el.scrollTop = top + ROW - el.clientHeight;
}
watch(
  () => fs.value.reveal?.seq,
  async () => {
    const r = fs.value.reveal;
    if (!r) return;
    await nextTick();
    const i = indexOfPath(r.path);
    if (i >= 0) scrollToIndex(i, true);
  },
);

// ---- FLIP and entering rows ----
const enterKeys = ref<Record<string, number>>({});
const reduced = () => document.documentElement.classList.contains("rm");
async function withFlip(mutate: () => void | Promise<void>) {
  const before = new Map<string, number>();
  for (const v of visible.value) before.set(v.r.key, v.i);
  await mutate();
  await nextTick();
  if (reduced()) return;
  const fresh: string[] = [];
  const moves: [string, number, number][] = [];
  for (const v of visible.value) {
    const old = before.get(v.r.key);
    if (old === undefined) fresh.push(v.r.key);
    else if (old !== v.i) moves.push([v.r.key, old, v.i]);
  }
  fresh.slice(0, 16).forEach((k, n) => (enterKeys.value[k] = n));
  window.setTimeout(() => (enterKeys.value = {}), 700);
  await nextTick();
  const host = scroller.value;
  if (!host) return;
  for (const [key, from, to] of moves) {
    const el = host.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`);
    el?.animate([{ transform: `translateY(${from * ROW}px)` }, { transform: `translateY(${to * ROW}px)` }], { duration: 220, easing: "cubic-bezier(.45,0,.2,1)" });
  }
}

// ---- columns ----
const colShown = (c: ColDef) => {
  const p = prefs.value;
  if (c.optional) return !!p.shown[c.key];
  if (p.hidden[c.key]) return false;
  if (narrow.value && c.narrow && !p.forceNarrow[c.key]) return false;
  return true;
};
const cols = computed(() => COLS.filter(colShown));
const colW = (c: ColDef) => prefs.value.widths[c.key] ?? (narrow.value && c.wNarrow ? c.wNarrow : c.w);
const widthVars = computed(() => Object.fromEntries(COLS.map((c) => [`--w-${c.key}`, `${colW(c)}px`])));
const sortKey = computed(() => prefs.value.sortKey);
const sortDir = computed(() => prefs.value.sortDir);
async function sortBy(key: ColKey | "name") {
  await withFlip(() => files.setSort(wc.value, key));
}

// resizing
const rz = ref<{ key: ColKey; x: number; w: number } | null>(null);
function startResize(e: PointerEvent, c: ColDef) {
  e.preventDefault();
  e.stopPropagation();
  const root = (e.currentTarget as HTMLElement).closest(".ftbl") as HTMLElement;
  const left = root.getBoundingClientRect().left;
  const startX = e.clientX;
  const startW = colW(c);
  const move = (ev: PointerEvent) => {
    const w = Math.max(c.min, Math.min(600, startW + (c.right || true ? ev.clientX - startX : 0)));
    files.setWidth(wc.value, c.key, w);
    rz.value = { key: c.key, x: ev.clientX - left, w: Math.round(w) };
  };
  const up = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    rz.value = null;
  };
  rz.value = { key: c.key, x: e.clientX - left, w: startW };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
}
let canvas: CanvasRenderingContext2D | null = null;
function fitWidth(c: ColDef) {
  canvas ??= document.createElement("canvas").getContext("2d");
  if (!canvas) return;
  canvas.font = `12.5px ${getComputedStyle(document.body).fontFamily}`;
  let max = canvas.measureText(c.label).width + 24;
  for (const r of itemRows.value.slice(0, 600)) max = Math.max(max, canvas.measureText(plainCell(c.key, r.item)).width + 24);
  files.setWidth(wc.value, c.key, Math.max(c.min, Math.min(240, Math.ceil(max))));
}

// ---- cells ----
const lockOf = (i: DirItem) => fs.value.locks[i.path]?.info ?? null;
function plainCell(key: ColKey, i: DirItem): string {
  switch (key) {
    case "st":
      return i.status;
    case "rev":
      return i.commit_revision != null ? String(i.commit_revision) : "—";
    case "who":
      return i.commit_author ?? "";
    case "date":
      return i.commit_date ? fmtWhen(i.commit_date, narrow.value) : i.mtime ? t("本地 {time}", { time: fmtWhen(i.mtime, narrow.value) }) : "";
    case "size":
      return i.kind === "dir" || isGone(i) ? "—" : fmtSize(i.size);
    case "kind":
      return kindOf(i)[0];
    case "wrev":
      return i.revision != null ? String(i.revision) : "—";
    case "mtime":
      return i.kind === "dir" || i.status === "missing" ? "" : fmtWhen(i.mtime, narrow.value);
    case "owner":
      return i.lock?.owner ?? lockOf(i)?.server?.owner ?? "";
  }
}
const countOf = (i: DirItem) => (counts.value ? counts.value.total.get(i.path) ?? 0 : i.child_changes ?? 0);
const confOf = (i: DirItem) => (counts.value ? counts.value.conf.get(i.path) ?? 0 : 0);

// ---- selection ----
const selSet = computed(() => new Set(fs.value.selected));
const single = computed(() => fs.value.selected.length === 1);
const selectedItems = computed<DirItem[]>(() => fs.value.selected.map((p) => files.findItem(wc.value, p)).filter((i): i is DirItem => !!i));
// The inspector takes room from the list: keep the focused row in view.
watch(
  () => [prefs.value.inspOpen, selectedItems.value.length > 0, fs.value.focus],
  async () => {
    await nextTick();
    measure();
    const f = fs.value.focus;
    if (f) scrollToIndex(indexOfPath(f));
  },
  { flush: "post" },
);

const pillIndex = computed(() => {
  if (!single.value) return -1;
  return indexOfPath(fs.value.selected[0]);
});
const pillJump = ref(false);
function select(paths: string[], focus?: string | null) {
  files.select(wc.value, paths, focus);
}
function rowClick(e: MouseEvent, r: ItemRow) {
  if (fs.value.renaming) return;
  const p = r.item.path;
  const order = itemRows.value.map((x) => x.item.path);
  if (e.shiftKey && fs.value.anchor && order.includes(fs.value.anchor)) {
    const a = order.indexOf(fs.value.anchor);
    const b = order.indexOf(p);
    fs.value.selected = order.slice(Math.min(a, b), Math.max(a, b) + 1);
    fs.value.focus = p;
  } else if (e.metaKey || e.ctrlKey) {
    fs.value.selected = selSet.value.has(p) ? fs.value.selected.filter((x) => x !== p) : [...fs.value.selected, p];
    fs.value.focus = p;
    fs.value.anchor = p;
  } else {
    select([p]);
    fs.value.anchor = p;
  }
}
function rowDbl(r: ItemRow) {
  if (fs.value.renaming) return;
  const i = r.item;
  if (searching.value) {
    if (i.kind === "dir") void actions.showInAll(i.path);
    else if (!isGone(i)) openItems([i]);
    else openInspector(i);
    return;
  }
  if (r.expandable && i.kind === "dir") void toggleDir(r);
  else if (i.kind !== "dir" && !isGone(i)) openItems([i]);
  else openInspector(i);
}
const openStore = useOpenFileStore();
function openItems(list: DirItem[]) {
  void openStore.open(list.filter((i) => i.kind !== "dir" && !isGone(i)).map((i) => ({ name: i.name, local: actions.abs(i.path) })));
}
/** ⌘↓ on macOS (Enter renames there, as in Finder), Enter on Windows: what a double click does, for the whole selection. */
function activate(r: ItemRow) {
  const picked = selectedItems.value.length > 1 && selSet.value.has(r.item.path) ? selectedItems.value : [];
  if (picked.length) openItems(picked);
  else rowDbl(r);
}
function openInspector(i: DirItem, tab?: "detail" | "diff") {
  files.setPref(wc.value, "inspOpen", true);
  if (tab) files.setPref(wc.value, "tabPref", tab);
  else if (itemChanged(i) && i.kind !== "dir") files.setPref(wc.value, "tabPref", "diff");
}
async function toggleDir(r: ItemRow, force?: boolean) {
  await withFlip(() => files.toggle(wc.value, r.head, force ?? !r.open));
}

// ---- keyboard ----
function moveTo(path: string, extend: boolean) {
  const order = itemRows.value.map((x) => x.item.path);
  const f = fs.value;
  if (extend && f.anchor && order.includes(f.anchor)) {
    const a = order.indexOf(f.anchor);
    const b = order.indexOf(path);
    f.selected = order.slice(Math.min(a, b), Math.max(a, b) + 1);
    f.focus = path;
  } else {
    select([path]);
    f.anchor = path;
  }
  scrollToIndex(indexOfPath(path));
}
/** 快速查看（空格）：当前看得到的文件依次排开，↑ ↓ 换文件。 */
function quickLook(at: ItemRow) {
  const items: QlItem[] = [];
  let index = 0;
  for (const r of itemRows.value) {
    const i = r.item;
    if (i.kind === "dir" || i.status === "excluded" || i.status === "missing" || i.status === "deleted") continue;
    if (i.path === at.item.path) index = items.length;
    items.push({ id: i.path, name: i.name, local: actions.abs(i.path), source: i.status === "unversioned" || i.status === "added" ? t("工作副本，还没入库") : t("工作副本") });
  }
  void extras.quickLookOpen(items, index);
}
const terminalDir = (i: DirItem): FMenuItem => ({ label: i.kind === "dir" ? t("在终端中打开") : t("在终端中打开所在目录"), icon: Terminal, run: () => void extras.openInTerminal(actions.abs(i.path), wc.value) });
function onKey(e: KeyboardEvent) {
  if (fs.value.renaming || e.isComposing) return;
  const meta = e.metaKey || e.ctrlKey;
  const order = itemRows.value;
  const cur = fs.value.focus ? order.findIndex((r) => r.item.path === fs.value.focus) : -1;
  const curRow = cur >= 0 ? order[cur] : null;
  if (mac.value && e.metaKey && e.key === "ArrowDown") {
    e.preventDefault();
    if (curRow) activate(curRow);
  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    if (!order.length) return;
    const next = order[Math.max(0, Math.min(order.length - 1, cur + (e.key === "ArrowDown" ? 1 : -1)))];
    moveTo(next.item.path, e.shiftKey);
  } else if (e.key === "Home" || e.key === "End") {
    e.preventDefault();
    if (order.length) moveTo(order[e.key === "Home" ? 0 : order.length - 1].item.path, e.shiftKey);
  } else if (e.key === "ArrowRight" && curRow && !searching.value) {
    e.preventDefault();
    if (curRow.item.kind === "dir" && curRow.expandable && !curRow.open) void toggleDir(curRow, true);
    else if (curRow.open && order[cur + 1] && order[cur + 1].depth > curRow.depth) moveTo(order[cur + 1].item.path, false);
  } else if (e.key === "ArrowLeft" && curRow && !searching.value) {
    e.preventDefault();
    if (curRow.open) void toggleDir(curRow, false);
    else {
      const par = order.slice(0, cur).reverse().find((r) => r.depth < curRow.depth);
      if (par) moveTo(par.item.path, false);
    }
  } else if (e.key === " ") {
    e.preventDefault();
    if (extras.ql.open) return;
    if (curRow && curRow.item.kind !== "dir" && curRow.item.status !== "excluded") quickLook(curRow);
    else files.setPref(wc.value, "inspOpen", !prefs.value.inspOpen);
  } else if (e.key === "F2" || (e.key === "Enter" && mac.value && !meta)) {
    e.preventDefault();
    if (curRow && single.value && canRename(curRow.item)) actions.rename(curRow.item.path);
  } else if (e.key === "Enter" && !mac.value && curRow) {
    e.preventDefault();
    activate(curRow);
  } else if (meta && e.key.toLowerCase() === "o") {
    e.preventDefault();
    if (curRow) openInspector(curRow.item, "diff");
  } else if (e.key === "Delete" || (e.key === "Backspace" && e.metaKey)) {
    e.preventDefault();
    const sel = selectedItems.value.filter((i) => i.status !== "external" || true);
    if (sel.length) actions.del(sel.map((i) => i.path));
  } else if (meta && e.key.toLowerCase() === "a") {
    e.preventDefault();
    fs.value.selected = order.map((r) => r.item.path);
  } else if (e.key === "Escape") {
    if (fs.value.selected.length > 1 && fs.value.focus) select([fs.value.focus]);
  } else if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) {
    e.preventDefault();
    if (curRow) {
      const el = scroller.value?.querySelector<HTMLElement>(`[data-key="${CSS.escape(curRow.key)}"]`);
      const r = (el ?? scroller.value)?.getBoundingClientRect();
      if (r) openMenuFor(curRow, r.left + 80, r.bottom);
    }
  }
}

// ---- toolbar ----
const showIgnored = computed(() => prefs.value.showIgnored);
const onlyChanged = computed(() => prefs.value.onlyChanged);
const rootHint = computed(() => (fs.value.rootProps.length ? t("根目录的属性有改动（{props}）", { props: listText(fs.value.rootProps) }) : snap.value?.items.some((s) => s.path === "." && s.prop_status === "modified") ? t("根目录的属性有改动") : ""));
const foundN = computed(() => rows.value.filter((r) => r.t === "item").length);
const crawling = computed(() => fs.value.crawl.running);
function collapseAll() {
  void withFlip(() => files.collapseAll(wc.value));
}

// ---- empty states ----
type Empty = { icon: unknown; tone?: string; title: string; text: string; acts: { label: string; run: () => void; primary?: boolean }[] };
const emptyState = computed<Empty | null>(() => {
  const root = rootState.value;
  if (!root || root.phase === "loading" || (root.phase === "error" && !root.items.length)) return null;
  const q = fs.value.search.trim();
  if (q) {
    if (foundN.value > 0 || crawling.value) return null;
    const only = onlyChanged.value;
    return {
      icon: SearchX,
      title: t("没有名称包含「{q}」的文件", { q }),
      text: t("在整个工作副本里按文件名查找，不查路径和文件内容。忽略的文件不在结果里。") + (only ? t("现在只看有改动的文件。") : ""),
      acts: [{ label: t("清除搜索"), run: () => (fs.value.search = "") }, ...(only ? [{ label: t("关掉「只看有改动」"), run: () => files.setPref(wc.value, "onlyChanged", false) }] : [])],
    };
  }
  if (root.items.length === 0 && !onlyChanged.value) {
    return {
      icon: FolderSearch,
      title: t("这个工作副本里还没有文件"),
      text: t("仓库的这一层是空的。把文件放进 {wc} 后，它们会以「未跟踪」出现在这里，加入版本控制后就能提交。", { wc: wc.value }),
      acts: [{ label: t("在{app}中显示", { app: fileManagerName() }), run: () => actions.reveal("") }],
    };
  }
  if (onlyChanged.value && rows.value.filter((r) => r.t === "item").length === 0) {
    return {
      icon: CircleCheck,
      tone: "ok",
      title: t("没有本地改动"),
      text: t("工作副本和{base}一致。关掉「只看有改动」可以看到全部文件。", { base: snap.value?.revision != null ? ` r${snap.value.revision} ` : t("基准", { ctx: "inline" }) }),
      acts: [{ label: t("显示全部文件"), run: () => files.setPref(wc.value, "onlyChanged", false) }],
    };
  }
  return null;
});

// ---- rename ----
const renameInput = ref<HTMLInputElement[] | HTMLInputElement | null>(null);
const siblingsOf = (p: string) => (fs.value.dirs[parentOf(p)]?.items ?? []).map((i) => i.name);
const renameCheck = computed(() => {
  const r = fs.value.renaming;
  if (!r) return null;
  return checkName(r.value, nameOf(r.path), siblingsOf(r.path));
});
const canRename = (i: DirItem) => !isUnversioned(i) && i.status !== "missing" && i.status !== "external" && !i.external;
watch(
  () => fs.value.renaming?.path,
  async (p) => {
    if (!p) return;
    const idx = indexOfPath(p);
    if (idx >= 0) scrollToIndex(idx);
    await nextTick();
    const el = Array.isArray(renameInput.value) ? renameInput.value[0] : renameInput.value;
    if (el) {
      el.focus();
      el.setSelectionRange(0, stemEnd(el.value));
    }
  },
);
async function renameKey(e: KeyboardEvent, i: DirItem) {
  if (e.key === "Escape") {
    e.stopPropagation();
    files.cancelRename(wc.value);
    scroller.value?.focus();
  } else if (e.key === "Enter" && !e.isComposing) {
    e.preventDefault();
    await renameCommit(i);
  }
}
async function renameCommit(i: DirItem) {
  const r = fs.value.renaming;
  const chk = renameCheck.value;
  if (!r || !chk) return;
  if (chk.kind === "error") return;
  if (r.value === nameOf(i.path)) {
    files.cancelRename(wc.value);
    scroller.value?.focus();
    return;
  }
  await files.commitRename(wc.value, i.path, r.value);
  scroller.value?.focus();
}
function renameBlur(i: DirItem) {
  const chk = renameCheck.value;
  if (!fs.value.renaming) return;
  if (!chk || chk.kind === "error") files.cancelRename(wc.value);
  else void renameCommit(i);
}

// ---- drag to move ----
interface DragState { paths: string[]; x: number; y: number; over: string | null; hoverOpen: boolean; copy: boolean }
const drag = ref<DragState | null>(null);
let pending: { x: number; y: number; path: string; id: number } | null = null;
let hoverTimer = 0;
let scrollRaf = 0;
const draggable = (i: DirItem) => !isUnversioned(i) && i.status !== "excluded" && i.status !== "missing" && i.status !== "external" && !i.external && i.status !== "deleted";
function rowDown(e: PointerEvent, r: ItemRow) {
  if (e.button !== 0 || fs.value.renaming || searching.value || !draggable(r.item)) return;
  if ((e.target as HTMLElement).closest(".fchev,.rn")) return;
  pending = { x: e.clientX, y: e.clientY, path: r.item.path, id: e.pointerId };
  window.addEventListener("pointermove", dragMove);
  window.addEventListener("pointerup", dragUp);
  window.addEventListener("keydown", dragKey, true);
}
const validTarget = (r: Row | undefined, paths: string[], copy = false): r is ItemRow => {
  if (!r || r.t !== "item" || r.item.kind !== "dir" || isUnversioned(r.item) || ["missing", "deleted", "external", "excluded"].includes(r.item.status) || r.item.external) return false;
  const t = r.item.path;
  if (paths.some((p) => t === p || t.startsWith(`${p}/`))) return false;
  if (!copy && paths.every((p) => parentOf(p) === t)) return false;
  return true;
};
function dragMove(e: PointerEvent) {
  if (!drag.value) {
    if (!pending || Math.hypot(e.clientX - pending.x, e.clientY - pending.y) < 5) return;
    const p = pending.path;
    const sel = selSet.value.has(p) ? fs.value.selected : [p];
    const paths = sel.filter((x) => {
      const it = files.findItem(wc.value, x);
      return it && draggable(it);
    });
    if (!paths.length) return cleanup();
    if (!selSet.value.has(p)) select([p]);
    drag.value = { paths, x: e.clientX, y: e.clientY, over: null, hoverOpen: false, copy: e.altKey };
    document.body.style.cursor = "grabbing";
  }
  const d = drag.value;
  d.x = e.clientX;
  d.y = e.clientY;
  d.copy = e.altKey;
  const sc = scroller.value;
  if (!sc) return;
  const rect = sc.getBoundingClientRect();
  const inside = e.clientX >= rect.left && e.clientX <= rect.right && e.clientY >= rect.top && e.clientY <= rect.bottom;
  const idx = Math.floor((e.clientY - rect.top + sc.scrollTop) / ROW);
  const row = inside ? rows.value[idx] : undefined;
  const over = validTarget(row, d.paths, d.copy) ? row.item.path : null;
  if (over !== d.over) {
    d.over = over;
    d.hoverOpen = false;
    window.clearTimeout(hoverTimer);
    if (over && row && row.t === "item" && !row.open && !reduced()) {
      hoverTimer = window.setTimeout(() => {
        if (drag.value?.over === over) {
          drag.value.hoverOpen = true;
          window.setTimeout(() => {
            if (drag.value?.over === over && row.t === "item") void toggleDir(row, true);
          }, 0);
        }
      }, 700);
      window.setTimeout(() => {
        if (drag.value?.over === over && !drag.value.hoverOpen) drag.value.hoverOpen = false;
      }, 0);
    }
  }
  // edge scrolling
  cancelAnimationFrame(scrollRaf);
  const edge = e.clientY - rect.top < 36 ? -1 : rect.bottom - e.clientY < 36 ? 1 : 0;
  if (edge && inside) {
    const step = () => {
      sc.scrollTop += edge * 10;
      scrollRaf = requestAnimationFrame(step);
    };
    scrollRaf = requestAnimationFrame(step);
  }
}
function dragUp() {
  const d = drag.value;
  const target = d?.over ?? null;
  const paths = d?.paths ?? [];
  cleanup();
  if (d && target !== null && d.copy) {
    // Copy inside the working copy asks nothing: a taken name gets " 2", and the pod offers an undo for 10 seconds.
    void (async () => {
      for (const p of paths) await files.copyInWc(wc.value, p, joinPath(target, nameOf(p)));
    })();
  } else if (d && target !== null) files.openDialog({ kind: "move", sources: paths, dest: target });
}
function dragKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.stopPropagation();
    cleanup();
  }
}
function cleanup() {
  window.removeEventListener("pointermove", dragMove);
  window.removeEventListener("pointerup", dragUp);
  window.removeEventListener("keydown", dragKey, true);
  window.clearTimeout(hoverTimer);
  cancelAnimationFrame(scrollRaf);
  document.body.style.cursor = "";
  pending = null;
  drag.value = null;
}
onBeforeUnmount(cleanup);
const dragItem = computed(() => (drag.value ? files.findItem(wc.value, drag.value.paths[0]) : null));
const dropName = computed(() => (drag.value?.over ? nameOf(drag.value.over) : ""));

// ---- inspector ----
const inspCloseTimer = ref(0);
const gripping = ref(false);
const gripTip = ref(false);
const inspH = computed(() => {
  const h = prefs.value.inspH;
  return narrow.value ? Math.min(h, 216) : h;
});
function startGrip(e: PointerEvent) {
  e.preventDefault();
  const root = (e.currentTarget as HTMLElement).closest(".ftbl") as HTMLElement;
  const startY = e.clientY;
  const startH = prefs.value.inspH;
  const maxH = () => Math.max(150, Math.floor((root.getBoundingClientRect().height - 44 - 30) * 0.6));
  gripping.value = true;
  gripTip.value = true;
  const move = (ev: PointerEvent) => {
    files.setPref(wc.value, "inspH", Math.round(Math.max(150, Math.min(maxH(), startH + startY - ev.clientY))));
  };
  const up = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    gripping.value = false;
    window.setTimeout(() => (gripTip.value = false), 600);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
}
function closeInsp() {
  files.setPref(wc.value, "inspOpen", false);
  window.clearTimeout(inspCloseTimer.value);
}
function locateFromInsp(path: string) {
  void files.locatePath(wc.value, path);
}

// ---- context menu ----
const menu = ref<{ x: number; y: number; items: () => FMenuItem[] } | null>(null);
/** Worked out again when the language changes, so the open menu follows it. */
const menuItems = computed(() => (menu.value ? menu.value.items() : []));
const SEP: FMenuItem = { sep: true };
const kb = (m: string, w: string) => (mac.value ? m : w);
function lockGroup(i: DirItem): FMenuItem[] {
  if (i.kind !== "file" || isUnversioned(i) || ["added", "deleted", "missing", "external"].includes(i.status) || i.external) return [];
  const info = lockOf(i);
  if (info?.state === "other") return [{ label: t("强制解除 {owner} 的锁…", { owner: info.server?.owner ?? t("别人") }), icon: Lock, danger: true, run: () => actions.breakLock(i) }];
  if (i.locked && info?.state !== "stolen" && info?.state !== "broken") return [{ label: t("解锁"), icon: Lock, run: () => void actions.unlock([i.path]) }];
  return [{ label: t("加锁…"), icon: Lock, run: () => actions.lock([i.path]) }];
}
function ignoreItems(i: DirItem): FMenuItem {
  const dirLabel = parentOf(i.path) === "" ? t("根目录") : parentOf(i.path);
  const out: FMenuItem[] = [{ head: t("写入{dir}的 svn:ignore", { dir: dirLabel }), ui: true }];
  if (i.kind === "dir") out.push({ label: t("忽略这个目录 {name}", { name: i.name }), run: () => actions.ignore([i.path], "dir") });
  else {
    out.push({ label: t("忽略这个文件 {name}", { name: i.name }), run: () => actions.ignore([i.path], "file") });
    const ext = extOf(i.name);
    if (ext) out.push({ label: t("忽略所有 *.{ext}", { ext }), sub: t("只在这一层目录"), run: () => actions.ignore([i.path], "pattern") });
  }
  return { label: t("忽略", { ctx: "svn" }), icon: EyeOffIcon, children: out };
}
const EyeOffIcon = EyeOff;
async function copyUrl(i: DirItem) {
  try {
    const d = await files.readDetail(wc.value, i.path);
    if (d.url) await actions.copyText(d.url, () => t("已复制 URL"));
  } catch {
    pod.result({ wcPath: wc.value, tone: "err", title: () => t("没能取得 URL"), persistent: true });
  }
}
/** "用默认程序打开": none for folders; disabled, with the reason, for a file that is not on disk. */
function openEntries(list: DirItem[]): FMenuItem[] {
  const files = list.filter((i) => i.kind !== "dir");
  if (!files.length) return [];
  const there = files.filter((i) => !isGone(i));
  const why = files[0].status === "deleted" ? t("这个文件已经删除") : t("磁盘上没有它");
  const label = list.length > 1 ? t("用默认程序打开 {n} 个文件", { n: there.length || files.length }) : t("用默认程序打开");
  const kbd = list.length === 1 && files[0].kind !== "dir" ? kb("⌘↓", "Enter") : undefined;
  return [{ label, icon: ExternalLink, kb: kbd, disabled: !there.length, why, sub: there.length ? undefined : why, run: () => openItems(there) }];
}
function menuFor(r: ItemRow): FMenuItem[] {
  const i = r.item;
  const sel = selectedItems.value;
  const head: FMenuItem = { head: i.path };
  if (sel.length > 1 && selSet.value.has(i.path)) {
    const rev = sel.filter((x) => ["modified", "added", "deleted", "replaced", "conflicted", "missing"].includes(x.status) || x.prop_status === "modified");
    const unt = sel.filter((x) => x.status === "unversioned");
    const out: FMenuItem[] = [];
    if (rev.length) out.push({ label: t("还原 {n} 项…", { n: rev.length }), icon: Undo2, run: () => actions.revert(rev.map((x) => x.path)) });
    if (unt.length) {
      out.push({ label: t("加入版本控制 {n} 项…", { n: unt.length }), icon: Plus, run: () => actions.add(unt.map((x) => x.path)) });
      out.push({ label: t("忽略 {n} 项…", { n: unt.length }), icon: EyeOff, run: () => actions.ignore(unt.map((x) => x.path), "file") });
    }
    const movable = sel.filter(draggable);
    out.push(SEP, { label: t("移动 {n} 项到…", { n: movable.length }), icon: FolderInput, disabled: !movable.length, run: () => actions.move(movable.map((x) => x.path)) });
    out.push({ label: t("删除 {n} 项…", { n: sel.length }), icon: Trash2, danger: true, kb: kb("⌘⌫", "Delete"), run: () => actions.del(sel.map((x) => x.path)) });
    const lk = sel.filter((x) => lockGroup(x).length && !x.locked);
    if (lk.length) out.push(SEP, { label: t("加锁 {n} 项…", { n: lk.length }), icon: Lock, run: () => actions.lock(lk.map((x) => x.path)) });
    const tracked = sel.filter((x) => x.kind !== "dir" && x.status !== "unversioned" && x.status !== "ignored" && x.status !== "added");
    if (tracked.length >= 2) out.push(SEP, { label: t("在时间线里比较"), sub: t("{n} 个文件的历史放在一起看", { n: tracked.length }), icon: GitCompareArrows, run: () => tls.compare(wc.value, tracked.map((x) => x.path)) });
    const openers = openEntries(sel);
    if (openers.length) out.push(SEP, ...openers);
    out.push(SEP, { label: t("复制 {n} 个路径", { n: sel.length }), icon: Copy, run: () => void actions.copyPath(sel.map((x) => x.path)) });
    return [{ head: t("已选 {n} 项", { n: sel.length }), ui: true }, ...out];
  }
  const reveal: FMenuItem = { label: t("在{app}中显示", { app: fileManagerName() }), icon: FolderOpen, run: () => actions.reveal(i.path) };
  const copy: FMenuItem = { label: t("复制路径"), icon: Copy, kb: kb("⌥⌘C", "Ctrl+Shift+C"), run: () => void actions.copyPath([i.path]) };
  const url: FMenuItem = { label: t("复制 URL"), icon: Link2, run: () => void copyUrl(i) };
  if (i.status === "excluded") {
    return [
      head,
      { label: t("取回这个目录…"), sub: t("从服务器把它放回工作副本"), icon: FolderDown, run: () => actions.fetch(i.path) },
      { label: t("在仓库里浏览"), icon: FolderTree, run: () => void browseExcluded(i.path) },
      SEP,
      { label: t("复制路径"), icon: Copy, run: () => void actions.copyPath([i.path]) },
    ];
  }
  if (isIgnored(i)) return [head, { label: t("不再忽略…"), icon: Eye, run: () => actions.unignore(i.path) }, SEP, ...openEntries([i]), reveal, copy];
  const ql: FMenuItem = { label: t("快速查看"), kb: t("空格"), icon: Eye, run: () => quickLook(r) };
  if (i.status === "unversioned") {
    return [
      head,
      { label: t("在改动视图中显示"), icon: FileDiff, run: () => actions.inChanges(i.path) },
      { label: t("加入版本控制…"), icon: Plus, run: () => actions.add([i.path]) },
      ignoreItems(i),
      SEP,
      { label: t("移到{trash}…", { trash: trashName() }), icon: Trash2, danger: true, run: () => actions.del([i.path]) },
      SEP,
      ...openEntries([i]),
      ...(i.kind === "dir" ? [] : [ql]),
      reveal,
      terminalDir(i),
      copy,
      { ...url, disabled: true, why: t("还没有加入版本控制，没有 URL") },
    ];
  }
  const pair = files.pairOf(wc.value, i.path);
  if (i.status === "missing") {
    return [
      head,
      ...(pair ? [{ label: t("按改名修复（svn move）"), icon: FilePenLine, run: () => actions.fixPair(pair) } as FMenuItem] : []),
      { label: t("在改动视图中显示"), icon: FileDiff, run: () => actions.inChanges(i.path) },
      { label: i.revision != null ? t("还原（取回 r{rev}）…", { rev: i.revision }) : t("还原…"), icon: Undo2, run: () => actions.revert([i.path]) },
      ...(pair ? [] : [{ label: t("配对为改名…"), icon: FilePenLine, run: () => actions.manualPair(i.path) } as FMenuItem]),
      SEP,
      { label: t("改名"), icon: Pencil, disabled: true, why: t("磁盘上没有它，没法改名") },
      { label: t("移动到…"), icon: FolderInput, disabled: true, why: t("磁盘上没有它，没法移动") },
      { label: t("记为删除…"), icon: Trash2, danger: true, run: () => actions.del([i.path]) },
      SEP,
      { label: t("查看历史"), icon: History, run: () => actions.history(i.path) },
      { label: t("逐行追溯"), icon: FileSearch, disabled: true },
      SEP,
      ...openEntries([i]),
      { ...reveal, disabled: true },
      copy,
      url,
    ];
  }
  const dir = i.kind === "dir";
  const changed = itemChanged(i);
  const inner = countOf(i);
  const ren = canRename(i);
  const out: FMenuItem[] = [head];
  if (isConflict(i)) out.push({ label: t("解决冲突"), icon: GitMerge, run: () => actions.resolve(i.path) }, { label: t("在改动视图中显示"), icon: FileDiff, run: () => actions.inChanges(i.path) });
  else {
    if (pair) out.push({ label: t("按改名修复（svn move）"), icon: FilePenLine, run: () => actions.fixPair(pair) });
    if (changed && (!dir || i.prop_status === "modified")) out.push({ label: t("查看改动"), icon: FileDiff, kb: kb("⌘O", "Ctrl+O"), run: () => openInspector(i, "diff") });
    if (changed) out.push({ label: t("在改动视图中显示"), icon: FileDiff, run: () => actions.inChanges(i.path) });
    if (changed && (!dir || i.prop_status === "modified")) out.push({ label: t("还原…"), icon: Undo2, run: () => actions.revert([i.path]) });
    else if (dir && inner > 0) out.push({ label: t("还原里面的 {n} 处改动…", { n: inner }), icon: Undo2, run: () => actions.revert(snap.value?.items.filter((s) => s.path.startsWith(`${i.path}/`) && s.status !== "unversioned" && s.status !== "ignored").map((s) => s.path) ?? []) });
  }
  out.push(SEP);
  out.push({ label: t("改名"), icon: Pencil, kb: mac.value ? "↩" : "F2", disabled: !ren, why: t("这一项不能改名"), run: () => actions.rename(i.path) });
  out.push({ label: t("移动到…"), icon: FolderInput, disabled: !draggable(i), why: t("这一项不能移动"), run: () => actions.move([i.path]) });
  out.push({ label: t("删除…"), icon: Trash2, danger: true, kb: kb("⌘⌫", "Delete"), run: () => actions.del([i.path]) });
  out.push({ label: t("复制…"), sub: t("带着历史复制（svn copy）"), icon: CopyPlus, disabled: i.status === "added" && !i.copied && dir, why: t("还没提交的新目录不能复制"), run: () => actions.copy(i.path) });
  if (dir && i.path !== "." && i.path !== "" && i.status !== "added") out.push({ label: t("从工作副本中排除这个目录…"), sub: t("本地删掉，服务器上不变"), icon: EyeOff, run: () => actions.exclude(i.path) });
  if (dir && i.depth && i.depth !== "infinity" && i.depth !== "exclude") out.push({ label: t("取回这个目录…"), sub: i.depth === "empty" ? t("现在是空的，只取了目录本身") : t("里面还有没取回的内容"), icon: FolderDown, run: () => actions.fetch(i.path) });
  out.push(SEP, { label: t("查看历史"), icon: History, run: () => actions.history(i.path) });
  if (i.status !== "unversioned" && i.status !== "added") out.push({ label: t("恢复到某个版本…"), sub: t("在历史里挑一个版本，把它恢复回来"), icon: History, run: () => actions.history(i.path) });
  if (!dir) out.push({ label: t("逐行追溯"), icon: FileSearch, disabled: i.status === "added" && !i.copied, run: () => actions.history(i.path, true) });
  out.push({ label: t("编辑属性…"), icon: SlidersHorizontal, run: () => { openInspector(i, "detail"); files.setPref(wc.value, "tabPref", "props"); } });
  const lk = lockGroup(i);
  if (lk.length) out.push(SEP, ...lk);
  out.push(SEP, ...openEntries([i]), ...(dir ? [] : [ql]), reveal, terminalDir(i), copy, url);
  return out;
}
function openMenuFor(r: ItemRow, x: number, y: number) {
  menu.value = { x, y, items: () => menuFor(r) };
}
function rowMenu(e: MouseEvent, r: ItemRow) {
  e.preventDefault();
  if (fs.value.renaming) return;
  if (!selSet.value.has(r.item.path)) {
    select([r.item.path]);
    fs.value.anchor = r.item.path;
  }
  openMenuFor(r, e.clientX, e.clientY);
}
function headMenu(e: MouseEvent) {
  e.preventDefault();
  openColMenu(e.clientX, e.clientY);
}
const colBtn = ref<HTMLElement | null>(null);
function openColMenu(x?: number, y?: number) {
  const r = colBtn.value?.getBoundingClientRect();
  const build = (): FMenuItem[] => {
  const items: FMenuItem[] = [{ head: t("显示的列"), ui: true }, { label: t("名称"), check: true, checked: true, disabled: true }];
  for (const c of COLS.filter((c) => !c.optional)) {
    const on = !prefs.value.hidden[c.key] && !(narrow.value && c.narrow && !prefs.value.forceNarrow[c.key]);
    items.push({
      label: c.label,
      check: true,
      checked: on,
      hint: c.narrow ? t("窗口较窄时收起") : undefined,
      run: () => files.setColShown(wc.value, c.key, !colShown(c), narrow.value),
    });
  }
  items.push(SEP, { head: t("更多列"), ui: true });
  for (const c of COLS.filter((c) => c.optional)) {
    items.push({ label: c.label, check: true, checked: !!prefs.value.shown[c.key], run: () => files.setColShown(wc.value, c.key, !colShown(c), narrow.value) });
  }
  items.push(SEP, { label: t("恢复默认的列和列宽"), run: () => files.resetCols(wc.value) });
  return items;
  };
  menu.value = { x: x ?? (r ? r.right - 232 : 200), y: y ?? (r ? r.bottom + 6 : 100), items: build };
}

// ---- look of a row ----
const rowClass = (r: ItemRow, i: number) => ({
  zz: i % 2 === 1,
  "dir-row": r.item.kind === "dir",
  ign: isIgnored(r.item),
  excl: r.item.status === "excluded",
  msel: selSet.value.size > 1 && selSet.value.has(r.item.path),
  "sel-row": single.value && selSet.value.has(r.item.path),
  "focus-row": fs.value.focus === r.item.path,
  "ql-on": extras.ql.mark === r.item.path,
  flash: !!fs.value.flash[r.item.path],
  locate: fs.value.locate === r.item.path,
  "pair-hi": !!fs.value.pairHi && fs.value.pairHi === r.item.path,
  drop: drag.value?.over === r.item.path,
  dragsrc: !!drag.value && drag.value.paths.includes(r.item.path),
  renaming: fs.value.renaming?.path === r.item.path,
  enter: r.key in enterKeys.value,
});
const rowStyle = (r: Row, i: number) => ({ transform: `translateY(${i * ROW}px)`, "--i": enterKeys.value[r.key] ?? 0, "--y": `${i * ROW}px` });
watch(
  () => fs.value.selected.join("|"),
  () => {
    const p = single.value ? fs.value.selected[0] : null;
    const c = p ? files.pairOf(wc.value, p) : null;
    fs.value.pairHi = c ? (c.missing === p ? c.untracked : c.missing) : null;
  },
);
const nameClass = (i: DirItem) => ({ "nm-conf": isConflict(i), "nm-miss": i.status === "missing", "nm-del": i.status === "deleted" });
const fromText = (i: DirItem) => {
  if (i.moved_from) return parentOf(i.moved_from) === parentOf(i.path) ? t("改名自 {name}", { name: nameOf(i.moved_from) }) : t("移动自 {path}", { path: i.moved_from });
  if (i.moved_to) return parentOf(i.moved_to) === parentOf(i.path) ? t("已改名为 {name}", { name: nameOf(i.moved_to) }) : t("已移到 {path}", { path: i.moved_to });
  return "";
};
const chevOf = (r: ItemRow) => r.expandable && r.item.kind === "dir" && !isIgnored(r.item) && r.item.status !== "excluded" && !searching.value;
const skW = [0, 150, 190, 120];
const skCol = [150, 110, 130, 90, 140, 100, 120, 160, 96, 126, 108, 134, 144, 84, 118, 102];
const skName = (r: InfoRow) => (r.dir === "" ? skCol[(r.n ?? 0) % skCol.length] : skW[r.n ?? 1]);
const SK_CELL: Record<string, number> = { st: 52, rev: 30, who: 42, date: 84, size: 30, kind: 56, wrev: 30, mtime: 84, owner: 48 };
const skCell = (k: string, r: InfoRow) => ((SK_CELL[k] ?? 50) * (0.8 + (((r.n ?? 0) * 7) % 5) * 0.05));

defineExpose({ focusTable: () => scroller.value?.focus() });
</script>

<template>
  <section class="paper ftbl" :style="widthVars" :aria-label="t('全部文件')">
    <!-- 工具条 -->
    <div class="ftb">
      <Chip :active="onlyChanged" :aria-pressed="onlyChanged" @click="files.setPref(wc, 'onlyChanged', !onlyChanged)"><span v-if="!onlyChanged" class="dotc" />{{ t("只看有改动") }}</Chip>
      <Chip :active="showIgnored" :aria-pressed="showIgnored" @click="files.setShowIgnored(wc, !showIgnored)"><component :is="showIgnored ? Eye : EyeOff" class="ic" />{{ t("显示忽略的文件") }}</Chip>
      <button v-if="rootHint" type="button" class="roothint" :title="t('{hint}，点一下在改动视图里看', { hint: rootHint })" @click="actions.inChanges('.')"><Info class="ic" /><span class="trunc">{{ rootHint }}</span></button>
      <span class="sp" />
      <span v-if="excludedN" class="xtag" :title="t('{n} 个目录已从工作副本中排除，服务器上还在', { n: excludedN })"><EyeOff />{{ t("{n} 个目录已排除", { n: excludedN }) }}</span>
      <span v-if="crawling && searching" class="found"><LoaderCircle class="ic sm spin" style="vertical-align: -2px; margin-right: 4px" /><T k="正在读取整个工作副本，已找到 {count} 项"><template #count><b>{{ foundN }}</b></template></T></span>
      <span v-else-if="searching" class="found"><T k="找到 {count} 项"><template #count><b>{{ foundN }}</b></template></T></span>
      <Btn variant="ghost" size="sm" icon class="tbi" :title="t('全部收起')" :disabled="!Object.keys(fs.open).length" @click="collapseAll"><ChevronsDownUp /></Btn>
      <Btn variant="ghost" size="sm" icon :class="['tbi', { on: prefs.inspOpen }]" :title="prefs.inspOpen ? t('隐藏检查条（空格）') : t('显示检查条（空格）')" :aria-pressed="prefs.inspOpen" @click="files.setPref(wc, 'inspOpen', !prefs.inspOpen)"><PanelBottom /></Btn>
      <span ref="colBtn"><Btn variant="ghost" size="sm" icon class="tbi" :title="t('列')" @click="openColMenu()"><Columns3 /></Btn></span>
    </div>
    <div v-if="fs.refreshing || (rootState?.refreshing && !rootState?.items.length === false && fs.refreshing)" class="fthin"><i /></div>

    <!-- 表头 -->
    <div class="fth" role="row" @contextmenu="headMenu">
      <div :class="['fc fc-name', { on: sortKey === 'name', desc: sortKey === 'name' && sortDir === 'desc' }]" role="columnheader" :aria-sort="sortKey === 'name' ? (sortDir === 'asc' ? 'ascending' : 'descending') : 'none'" @click="sortBy('name')">
        <span class="lb">{{ t("名称") }}</span><ArrowUp v-if="sortKey === 'name'" />
      </div>
      <div
        v-for="c in cols"
        :key="c.key"
        :class="['fc', `fc-${c.key}`, 'col-anim', { on: sortKey === c.key, desc: sortKey === c.key && sortDir === 'desc', rt: c.right }]"
        role="columnheader"
        :aria-sort="sortKey === c.key ? (sortDir === 'asc' ? 'ascending' : 'descending') : 'none'"
        @click="sortBy(c.key)"
      >
        <span class="lb">{{ c.label }}</span><ArrowUp v-if="sortKey === c.key" />
        <span :class="['rz', { drag: rz?.key === c.key }]" @pointerdown="startResize($event, c)" @click.stop @dblclick.stop="fitWidth(c)" />
      </div>
      <div class="fc fc-end" />
    </div>
    <template v-if="rz"><div class="rz-guide" :style="{ left: `${rz.x}px` }" /><div class="rz-tip" :style="{ left: `${rz.x}px` }">{{ rz.w }} px</div></template>

    <!-- 行 -->
    <div ref="scroller" class="fscroll" tabindex="0" role="tree" :aria-label="t('全部文件')" aria-multiselectable="true" @scroll.passive="measure" @keydown="onKey">
      <div class="fvh" :style="{ height: `${totalH}px` }">
        <div :class="['fpill', { on: pillIndex >= 0 && !fs.renaming, jump: pillJump }]" :style="{ transform: `translateY(${Math.max(0, pillIndex) * ROW}px)` }" />
        <div class="frows">
          <template v-for="v in visible" :key="v.r.key">
            <!-- 文件或目录 -->
            <div
              v-if="v.r.t === 'item'"
              :data-key="v.r.key"
              :class="['fr', rowClass(v.r, v.i)]"
              :style="rowStyle(v.r, v.i)"
              role="treeitem"
              :aria-level="v.r.depth + 1"
              :aria-expanded="v.r.item.kind === 'dir' && chevOf(v.r) ? v.r.open : undefined"
              :aria-selected="selSet.has(v.r.item.path)"
              :title="v.r.item.path"
              @click="rowClick($event, v.r)"
              @dblclick="rowDbl(v.r)"
              @contextmenu="rowMenu($event, v.r)"
              @pointerdown="rowDown($event, v.r)"
            >
              <div class="fr-zb" /><div class="fr-hov" />
              <div class="fc fc-name" :style="{ paddingLeft: `${searching ? 14 : 8 + v.r.depth * 16}px` }">
                <button v-if="chevOf(v.r)" type="button" :class="['fchev', { open: v.r.open }]" :aria-label="v.r.open ? t('收起') : t('展开')" tabindex="-1" @click.stop="toggleDir(v.r)" @dblclick.stop><ChevronRight /></button>
                <span v-else-if="!searching" class="fchev none" />
                <component :is="v.r.item.kind === 'dir' ? (v.r.open ? FolderOpen : Folder) : kindOf(v.r.item)[1]" :class="['ficon', { dir: v.r.item.kind === 'dir' }]" />
                <input
                  v-if="fs.renaming?.path === v.r.item.path"
                  ref="renameInput"
                  v-model="fs.renaming.value"
                  :class="['rn', { bad: renameCheck?.kind === 'error' }]"
                  spellcheck="false"
                  :aria-label="t('新名称')"
                  @keydown="renameKey($event, v.r.item)"
                  @blur="renameBlur(v.r.item)"
                  @click.stop
                  @dblclick.stop
                />
                <span v-else :class="['nm', nameClass(v.r.item)]">
                  <span v-if="v.r.prefix" class="fchain">{{ v.r.prefix }}</span>
                  <template v-if="searching"><template v-for="(p, n) in hlParts(v.r.item.name, fs.search)" :key="n"><mark v-if="p.hit" class="hl">{{ p.t }}</mark><template v-else>{{ p.t }}</template></template></template>
                  <template v-else>{{ v.r.item.name }}</template>
                </span>
                <span v-if="fs.renaming?.path !== v.r.item.path" class="fmk">
                  <Lock v-if="v.r.item.locked && lockOf(v.r.item)?.state !== 'stolen' && lockOf(v.r.item)?.state !== 'broken'" class="mine" :title="t('你加的锁')" />
                  <LockKeyhole v-else-if="lockOf(v.r.item)?.state === 'stolen' || lockOf(v.r.item)?.state === 'broken'" class="lost new" :title="lockOf(v.r.item)?.state === 'stolen' ? t('锁被抢走') : t('锁已被打破')" />
                  <Lock v-else-if="lockOf(v.r.item)?.state === 'other'" class="other new" :title="t('{who} 锁定', { who: lockOf(v.r.item)?.server?.owner ?? t('别人') })" />
                  <Link2 v-if="v.r.item.status === 'external' || (v.r.item.external && v.r.item.kind === 'dir')" :title="t('外部定义')" />
                  <ArrowLeftRight v-if="v.r.item.switched" :title="t('已切换到别的分支')" />
                  <SlidersHorizontal v-if="v.r.item.has_props && !v.r.item.external" :title="t('svn 属性：{props}', { props: listText(v.r.item.props) })" />
                </span>
                <span v-if="fromText(v.r.item) && fs.renaming?.path !== v.r.item.path" class="ffrom">{{ fromText(v.r.item) }}</span>
                <span v-if="v.r.loc !== undefined" class="loc">{{ "\u200E" + (v.r.loc || t('工作副本根目录')) + "\u200E" }}</span>
                <span v-if="fs.renaming?.path === v.r.item.path && renameCheck && renameCheck.text" :class="['rn-err', { info: renameCheck.kind === 'info' }]" role="alert"><component :is="renameCheck.kind === 'info' ? Info : CircleAlert" />{{ renameCheck.text }}</span>
              </div>
              <div v-for="c in cols" :key="c.key" :class="['fc', `fc-${c.key}`, 'col-anim']">
                <StatusCell v-if="c.key === 'st'" :item="v.r.item" :pair="!!files.pairOf(wc, v.r.item.path)" :count="v.r.item.kind === 'dir' ? countOf(v.r.item) : 0" :conf="confOf(v.r.item)" :pop="!!fs.flash[v.r.item.path]" />
                <template v-else-if="c.key === 'date'"><span v-if="!v.r.item.commit_date && v.r.item.mtime && !isUnversioned(v.r.item) === false || (!v.r.item.commit_date && v.r.item.mtime)" class="dim">{{ t("本地") }}</span>{{ !v.r.item.commit_date && v.r.item.mtime ? " " : "" }}{{ v.r.item.commit_date ? fmtWhen(v.r.item.commit_date, narrow) : fmtWhen(v.r.item.mtime, narrow) }}</template>
                <template v-else-if="plainCell(c.key, v.r.item) === '—'"><span class="dim">—</span></template>
                <template v-else>{{ plainCell(c.key, v.r.item) }}</template>
              </div>
              <div class="fc fc-end" />
              <Btn v-if="v.r.item.status === 'excluded'" variant="out" size="xs" class="get" @click.stop="actions.fetch(v.r.item.path)"><FolderDown class="ic sm" />{{ t("取回") }}</Btn>
            </div>

            <!-- 正在读取 -->
            <div v-else-if="v.r.t === 'loading'" :data-key="v.r.key" class="fr ld" :style="{ ...rowStyle(v.r, v.i), paddingLeft: `${8 + v.r.depth * 16 + 28}px` }">
              <LoaderCircle class="loader" /><span>{{ t("正在读取 {name}", { name: v.r.name ?? "" }) }}</span><span class="cmd">svn status -v --depth immediates</span>
            </div>
            <!-- 骨架：列、缩进、图标位置和真实行一致 -->
            <div v-else-if="v.r.t === 'skeleton'" :data-key="v.r.key" :class="['fr', { zz: v.i % 2 === 1 }]" :style="rowStyle(v.r, v.i)" aria-hidden="true">
              <div class="fr-zb" />
              <div class="fc fc-name" :style="{ paddingLeft: `${8 + v.r.depth * 16}px` }">
                <span class="fchev none" /><Skeleton class="fsk-ic" :w="16" :h="16" /><Skeleton :w="skName(v.r)" :h="11" />
              </div>
              <div v-for="c in cols" :key="c.key" :class="['fc', `fc-${c.key}`, 'col-anim']"><Skeleton class="soft" :w="skCell(c.key, v.r)" :h="9" /></div>
              <div class="fc fc-end" />
            </div>
            <!-- 读取失败 -->
            <div v-else-if="v.r.t === 'error'" :data-key="v.r.key" class="fr err" :style="{ ...rowStyle(v.r, v.i), paddingLeft: `${8 + v.r.depth * 16 + 28}px` }">
              <div class="eb" /><CircleAlert class="ei" />
              <span class="et">{{ t("没能读取 {name}", { name: (v.r.dir === "" ? t('工作副本') : v.r.name) ?? "" }) }}</span><span class="raw1" :title="v.r.message">{{ v.r.message }}</span>
              <Btn variant="out" size="xs" @click="files.loadDir(wc, v.r.dir, { force: true })"><RefreshCw class="ic sm" />{{ t("重试") }}</Btn>
            </div>
            <!-- 提示 -->
            <div v-else :data-key="v.r.key" class="fr hint" :style="{ ...rowStyle(v.r, v.i), paddingLeft: `${8 + v.r.depth * 16 + 28}px` }">{{ v.r.message }}</div>
          </template>
        </div>
        <!-- 搜索：读取到上限 -->
        <div v-if="searching" class="fcap" :style="{ position: 'absolute', left: 0, right: 0, top: `${rows.length * ROW}px` }">
          <template v-if="fs.crawl.capped">
            <span>{{ t("已读 {n} 项，结果可能不完整。", { n: fs.crawl.scanned.toLocaleString("en-US") }) }}</span>
            <Btn variant="out" size="xs" @click="files.continueCrawl(wc)">{{ t("搜索整个工作副本（约 {n}+ 项，可能较慢）", { n: fs.crawl.scanned.toLocaleString("en-US") }) }}</Btn>
          </template>
          <span v-else-if="crawling" class="dim">{{ t("还在读取其余的目录…") }}</span>
        </div>
      </div>

      <!-- 空态 -->
      <div v-if="emptyState" class="fempty">
        <div>
          <div :class="['ic-box', emptyState.tone ?? 'pri']"><component :is="emptyState.icon" /></div>
          <h3>{{ emptyState.title }}</h3>
          <p>{{ emptyState.text }}</p>
          <div class="acts"><Btn v-for="a in emptyState.acts" :key="a.label" variant="out" size="sm" @click="a.run()">{{ a.label }}</Btn></div>
        </div>
      </div>
    </div>

    <!-- 检查条 -->
    <Inspector
      :wc="wc"
      :items="selectedItems"
      :changes="snap?.items ?? []"
      :actions="actions"
      :narrow="narrow"
      :open="prefs.inspOpen"
      :height="inspH"
      :dragging="gripping"
      :tip="gripTip"
      @close="closeInsp"
      @grip="startGrip"
      @locate="locateFromInsp"
    />

    <!-- 拖动 -->
    <Teleport to="body">
      <template v-if="drag && dragItem">
        <div class="dghost" :style="{ left: `${drag.x + 12}px`, top: `${drag.y + 8}px` }">
          <component :is="dragItem.kind === 'dir' ? Folder : kindOf(dragItem)[1]" :class="['ficon', { dir: dragItem.kind === 'dir' }]" /><span class="nm">{{ dragItem.name }}</span>
          <span v-if="drag.paths.length > 1" class="dcount">{{ drag.paths.length }}</span>
        </div>
        <div v-if="drag.over !== null" class="dtip" :style="{ left: `${drag.x + 28}px`, top: `${drag.y + 44}px` }"><component :is="drag.copy ? CopyPlus : FolderInput" />{{ drag.copy ? t('复制到') : t('移到') }} {{ dropName }}<template v-if="drag.hoverOpen && !drag.copy">　{{ t("停一下会展开") }}</template></div>
      </template>
    </Teleport>
  </section>

  <FilesMenu v-if="menu" :key="`${menu.x}:${menu.y}`" :x="menu.x" :y="menu.y" :items="menuItems" @close="menu = null" />
  <FileDialogs :wc="wc" />
</template>
