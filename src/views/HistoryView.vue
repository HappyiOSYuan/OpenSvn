<script setup lang="ts">
import { T } from "../i18n/T";
import { t, clauses, readText, type LiveText } from "../i18n";
import { ExternalLink, ArrowDownToLine, Calendar, Check, CircleAlert, Copy, Ellipsis, FileClock, FileDown, FileX, File as FileIcon, Folder, FolderOpen, GitBranch, GitBranchPlus, GitCompare, GitCompareArrows, Hash, History, Merge, Pin, RefreshCw, RotateCcw, Search, Undo2, User, X, Database } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { runWithAuth } from "../api/runWithAuth";
import { openDialog } from "../api/bridge";
import { useHistorySearch } from "../composables/useHistorySearch";
import { useAccessStore } from "../stores/access";
import IssueText from "../components/access/IssueText.vue";
import WcFormatCard from "../components/access/WcFormatCard.vue";
import HistoryCachePop from "../components/access/HistoryCachePop.vue";
import HistoryCacheOffer from "../components/access/HistoryCacheOffer.vue";
import { isSshKind, segments } from "../utils/access";
import { mergeEligible, svnBlame, svnIncomingLog, svnInfo, svnLog, svnRevisionFiles, toCommandError } from "../api/svn";
import type { BlameLine, CommandError, DiffFile, RevisionFile, SvnLogEntry } from "../api/types";
import BlameView from "../components/diff/BlameView.vue";
import DiffTools from "../components/diff/DiffTools.vue";
import DiffPanel from "../components/diff/DiffPanel.vue";
import DiffSkeleton from "../components/diff/DiffSkeleton.vue";
import FilterMenu, { type FilterItem } from "../components/history/FilterMenu.vue";
import Btn from "../components/ui/Btn.vue";
import EmptyState from "../components/ui/EmptyState.vue";
import ErrorState from "../components/ui/ErrorState.vue";
import FileStat from "../components/ui/FileStat.vue";
import Seg from "../components/ui/Seg.vue";
import ProgressBar from "../components/ui/ProgressBar.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import { useOpenFileStore } from "../stores/openFile";
import { urlOf } from "../utils/repo";
import { openContextMenu, openContextMenuAt, type ContextMenuItem } from "../composables/useContextMenu";
import CompareView from "../components/rev/CompareView.vue";
import TimelineView from "../components/timeline/TimelineView.vue";
import { useTimelineStore } from "../stores/timeline";
import "../styles/extras.css";
import { copyText } from "../utils/clipboard";
import { useCompareStore } from "../stores/compare";
import { useRestoreStore } from "../stores/restore";
import { useRevertStore } from "../stores/revert";
import { UNREACH_RE, useRelocateStore } from "../stores/relocate";
import { useUptoStore } from "../stores/upto";
import { useUpfStore } from "../stores/upf";
import { usePodStore } from "../stores/pod";
import { useNarrow } from "../composables/useNarrow";
import { useBranchStore } from "../stores/branch";
import { useMergeStore } from "../stores/merge";
import { refOf } from "../utils/branch";
import { DAYS_RANGE, DEFAULT_DAYS, useHistoryStore } from "../stores/history";
import { useWcStore } from "../stores/wc";
import { usePatchStore } from "../stores/patch";
import { useRepoStore } from "../stores/repo";
import { useWorkspaceStore } from "../stores/workspace";
import { fullDateTime, relativeDateTime, shortDateTime } from "../utils/format";
import { middleEllipsis, splitPath } from "../utils/wc";
import "../styles/history.css";

const PAGE = 30;
const route = useRoute();
const router = useRouter();
const ws = useWorkspaceStore();
const repo = useRepoStore();
const pt = usePatchStore();
const wc = useWcStore();
const hs = useHistoryStore();
const tls = useTimelineStore();
/** 列表 / 时间线：时间线读的是整段历史，所以「最近 30 天」换成「全部时间」，回到列表再换回来。 */
const inTimeline = computed(() => tls.on && !fmtIssue.value && !viewing.value && !target.value);
function setView(v: "list" | "timeline") {
  if (v === "timeline") {
    hs.enterTimeline();
    tls.on = true;
  } else {
    tls.on = false;
    hs.leaveTimeline();
  }
}
function timelineToList(rev: number) {
  setView("list");
  void jumpTo(rev);
}
const br = useBranchStore();
const mg = useMergeStore();
const rv = useRevertStore();
const rl = useRelocateStore();
const cmp = useCompareStore();
const rs = useRestoreStore();
const upto = useUptoStore();
const upf = useUpfStore();
const narrow = useNarrow();

const path = computed(() => ws.currentPath ?? "");
/** `?incoming=1`（工作区「查看」链接）：打开后直接选中服务器上最新的提交。新提交通知带的是那条的版本号。 */
const wantIncoming = computed(() => !!route.query.incoming);
/** Only the history of this file or directory (relative to the working copy root); empty = whole working copy. */
const target = computed(() => (typeof route.query.path === "string" ? route.query.path : ""));
const updating = computed(() => wc.updating !== null);

/** 在看别的分支或标签的历史：勾选版本可以合并到当前工作副本。 */
const viewing = computed(() => br.histView);
/** 看别的分支时，修订详情要按那个分支的地址取。 */
const baseUrl = computed(() => viewing.value?.url ?? pinnedBase.value ?? null);
const viewRef = computed(() => (viewing.value ? refOf(viewing.value.url) : null));
const eligible = ref<Set<number>>(new Set());
const picked = ref<number[]>([]);
const canPick = computed(() => !!viewing.value && viewing.value.kind !== "tag" && !br.hasLocal);
async function loadEligible() {
  eligible.value = new Set();
  picked.value = [];
  const v = viewing.value;
  if (!v) return;
  try {
    const list = await runWithAuth((c) => mergeEligible(path.value, v.url, c));
    if (viewing.value?.url === v.url) eligible.value = new Set(list.map((e) => e.revision));
  } catch {
    /* 读不到就不能勾选，列表照常显示 */
  }
}
function togglePick(rev: number) {
  if (!eligible.value.has(rev)) return;
  picked.value = picked.value.includes(rev) ? picked.value.filter((r) => r !== rev) : [...picked.value, rev].sort((a, b) => b - a);
}
function mergePicked() {
  const v = viewing.value;
  if (v) void mg.openPanel({ srcUrl: v.url, picked: [...picked.value] });
}
function closeViewing() {
  br.histView = null;
}

// ---- 统一搜索框：说明、作者、路径、版本号一起搜；有缓存在本机搜，没有就边读服务器边过滤 ----
const access = useAccessStore();
const headRev = computed(() => wc.snap(path.value)?.incoming?.head ?? wc.snap(path.value)?.revision ?? ws.current?.revision ?? null);
const fmtIssue = computed(() => access.issueOf(path.value));
const search = useHistorySearch({ path, enabled: computed(() => !target.value && !viewing.value), headRev });
/** 列表里没在搜的时候才把搜索词交给 svn log --search（文件历史、其他分支的历史）。 */
const listSearch = computed(() => (search.active ? "" : hs.search.trim()));
const FIELDS = [
  { value: "all" as const, get label() { return t("全部"); } },
  { value: "message" as const, get label() { return t("说明"); } },
  { value: "author" as const, get label() { return t("作者"); } },
  { value: "path" as const, get label() { return t("路径"); } },
];
const cacheOpen = ref(false);
const cacheSt = computed(() => access.cache[path.value]);
const cacheOn = computed(() => access.cacheComplete(path.value));
const cacheBusy = computed(() => !!access.cacheRunning[path.value]);
const cachePct = computed(() => {
  const p = access.cacheProgress[path.value];
  return p?.total ? Math.min(1, p.done / p.total) : 0;
});
const RING = 2 * Math.PI * 8.5;
function onCacheDoc(e: MouseEvent) {
  if (cacheOpen.value && !(e.target as HTMLElement).closest(".ah-cwrap")) cacheOpen.value = false;
}
function onCacheKey(e: KeyboardEvent) {
  if (cacheOpen.value && e.key === "Escape") {
    e.stopPropagation();
    cacheOpen.value = false;
  }
}
onMounted(() => {
  document.addEventListener("mousedown", onCacheDoc, true);
  document.addEventListener("keydown", onCacheKey, true);
});
onBeforeUnmount(() => {
  document.removeEventListener("mousedown", onCacheDoc, true);
  document.removeEventListener("keydown", onCacheKey, true);
});
// 打开历史时：读规则和缓存状态；有缓存就悄悄补上新版本
watch(
  path,
  async (p) => {
    if (!p) return;
    void access.ensureListening();
    void access.loadRules(p);
    const s = await access.loadCache(p);
    if (s?.state === "complete" && !access.cacheRunning[p]) void access.buildCache(p, "update");
  },
  { immediate: true },
);
const searchHeadline = computed(() => {
  const n = search.shown.length;
  if (search.phase === "loading" && !n) return t("正在搜索…");
  return t("找到 {n} 个", { n: `${n}${search.hasMore || (search.phase === "loading" && search.source === "server") ? "+" : ""}` });
});
const searchScope = computed(() => {
  const r = search.result;
  if (search.source === "cache") return t("在本机缓存里搜，{range}", { range: hs.days === DAYS_RANGE ? rangeText.value : hs.days ? t("最近 {days} 天", { days: hs.days }) : t("全部 {n} 个版本", { n: r?.cache.revision_count ?? cacheSt.value?.revision_count ?? "" }) });
  if (search.phase === "loading" || search.phase === "more") return search.scannedRev != null ? t("正在服务器上搜，已查到 r{rev}", { rev: search.scannedRev }) : t("正在服务器上搜…");
  if (r?.complete) return t("服务器上搜完 {n} 个版本，用了 {s} 秒", { n: r.scanned, s: Math.max(1, Math.round(r.elapsed_ms / 1000)) });
  return t("在服务器上搜，先显示最新的 {n} 个", { n: search.shown.length });
});
const showOffer = computed(() => search.active && search.source !== "cache" && !cacheOn.value && !access.offerDismissed[path.value] && search.phase !== "error");
const outsideShown = computed(() => search.source === "cache" && search.outside > 0 && hs.days !== 0);
function widenTime() {
  hs.days = 0;
}
const mark = (text: string, on: boolean) => segments(text, undefined, on ? search.query : "");
const pathHit = (h: { matched_paths: string[] }) => h.matched_paths[0] ?? "";
// 版本号不在当前目录的历史里：到仓库根上取这一个版本
const pinnedBase = ref<string | null>(null);
async function jumpRoot(rev: number) {
  try {
    const info = await svnInfo(path.value);
    const root = info.repository_root;
    const list = await runWithAuth((c) => svnLog(path.value, { limit: 1, before: rev + 1, target: root }, c));
    if (list[0]?.revision === rev) {
      pinnedBase.value = root;
      pinned.value = list[0];
      hs.selected = rev;
      hs.file = null;
      hs.mode = "diff";
    } else showNote(() => t("仓库里没有 r{rev}", { rev }));
  } catch (e) {
    showNote(toCommandError(e).message.split("\n")[0]);
  }
}

const subText = computed(() => {
  const u = ws.current?.url ?? "";
  return narrow.value ? u.split("/").slice(-2).join("/") : u;
});
/** 工作副本在仓库里的路径，如 /trunk/src/modules/settlement。 */
const wcPathLabel = computed(() => {
  const u = ws.current?.url ?? "";
  const m = u.match(/\/((?:trunk|branches\/[^/]+|tags\/[^/]+)(?:\/.*)?)$/);
  if (m) return `/${m[1].replace(/\/$/, "")}`;
  try {
    return decodeURIComponent(new URL(u).pathname).replace(/\/$/, "") || "/";
  } catch {
    return u || "/";
  }
});

// ---- list ----
const entries = ref<SvnLogEntry[]>([]);
const incEntries = ref<SvnLogEntry[]>([]);
const loading = ref(true);
const loadingMore = ref(false);
const hasMore = ref(false);
const error = ref<CommandError | null>(null);
/** 作者 → 已加载日志里的提交数（筛选作者时只有这位作者的日志，其他人的数字保持上次的）。 */
const authorCounts = ref<Record<string, number>>({});
const authors = computed(() => Object.keys(authorCounts.value).sort((a, b) => a.localeCompare(b, "zh-CN")));
const loadedCount = computed(() => Object.values(authorCounts.value).reduce((n, c) => n + c, 0));
const listEl = ref<HTMLElement | null>(null);
let listToken = 0;
let incToken = 0;
let autoPickedIncoming = false;
/** A revision opened from a blame block that is not in the loaded pages. */
const pinned = ref<SvnLogEntry | null>(null);
const note = ref<LiveText>("");
let noteTimer = 0;
function showNote(text: LiveText) {
  note.value = text;
  window.clearTimeout(noteTimer);
  noteTimer = window.setTimeout(() => (note.value = ""), 4000);
}

/** `fresh`：这是第一页，重新数。筛选了作者时日志里只有这个人，别人的数字留着上次的，这个人的已有就不动。 */
function rememberAuthors(list: SvnLogEntry[], fresh = false) {
  if (hs.author) {
    if (!(hs.author in authorCounts.value)) authorCounts.value = { ...authorCounts.value, [hs.author]: list.length };
    return;
  }
  const counts: Record<string, number> = fresh ? {} : { ...authorCounts.value };
  for (const e of list) if (e.author) counts[e.author] = (counts[e.author] ?? 0) + 1;
  authorCounts.value = counts;
}
const query = () => {
  const range = hs.days === DAYS_RANGE;
  return {
    search: listSearch.value || null,
    author: hs.author || null,
    sinceDays: range ? null : hs.days || null,
    startDate: range ? hs.from || null : null,
    endDate: range ? hs.to || null : null,
    target: viewing.value?.url ?? (target.value || null),
  };
};

// ---- 文件列表和差异区之间的分隔条 ----
const FILE_ROW = 26;
const FILES_PAD = 12;
const detEl = ref<HTMLElement | null>(null);
const detH = ref(0);
const headH = ref(0);
const gripping = ref(false);
function measureDet() {
  detH.value = detEl.value?.clientHeight ?? 0;
  headH.value = (detEl.value?.querySelector(".h2-dh") as HTMLElement | null)?.offsetHeight ?? 0;
}
/** 文件列表的最高像素：差异区至少留 160px，文件列表至少 3 行。 */
const filesMinPx = FILE_ROW * 3 + FILES_PAD;
const filesCapPx = computed(() => Math.max(filesMinPx, detH.value - headH.value - 160));
const filesMax = computed(() => {
  if (!detH.value) return 132;
  const r = hs.filesRatio;
  if (r !== null) return Math.round(Math.max(filesMinPx, Math.min(filesCapPx.value, r * detH.value)));
  // 默认：详情栏的 40%，不少于 5 行，窗口小时让差异区留出约 200px。
  return Math.round(Math.max(132, Math.min(detH.value * 0.4, detH.value - headH.value - 200)));
});
function startFilesGrip(e: PointerEvent) {
  e.preventDefault();
  const files = detEl.value?.querySelector(".h2-files") as HTMLElement | null;
  if (!files) return;
  measureDet();
  const startY = e.clientY;
  const startH = files.offsetHeight;
  gripping.value = true;
  const move = (ev: PointerEvent) => {
    const px = Math.max(filesMinPx, Math.min(filesCapPx.value, startH + ev.clientY - startY));
    hs.setFilesRatio(px / detH.value);
  };
  const up = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    gripping.value = false;
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
}
let detObserver: ResizeObserver | null = null;
watch(detEl, (el) => {
  detObserver?.disconnect();
  detObserver = null;
  if (!el) return;
  measureDet();
  detObserver = new ResizeObserver(measureDet);
  detObserver.observe(el);
});
onBeforeUnmount(() => detObserver?.disconnect());

async function loadFirst() {
  const seq = ++listToken;
  loading.value = true;
  loadingMore.value = false;
  error.value = null;
  try {
    let list = await runWithAuth((c) => svnLog(path.value, { limit: PAGE, ...query() }, c));
    // 纯数字或 r 加数字按修订号找：svn log --search 只查说明和路径，所以单独取这一个修订。
    const m = /^r?(\d+)$/i.exec(listSearch.value);
    if (m) {
      const n = Number(m[1]);
      if (!list.some((e) => e.revision === n)) {
        const one = await runWithAuth((c) => svnLog(path.value, { limit: 1, before: n + 1, author: hs.author || null, target: viewing.value?.url ?? (target.value || null) }, c));
        if (one[0]?.revision === n) list = [one[0], ...list];
      }
    }
    if (seq !== listToken) return;
    entries.value = list;
    hasMore.value = list.length >= PAGE;
    rememberAuthors(list, true);
    if (listEl.value) listEl.value.scrollTop = 0;
    if (!pinned.value && !list.some((e) => e.revision === hs.selected) && !incEntries.value.some((e) => e.revision === hs.selected)) {
      selectRevision(list[0]?.revision ?? null);
    }
  } catch (e) {
    if (seq !== listToken) return;
    entries.value = [];
    error.value = toCommandError(e);
    access.noteError(path.value, error.value);
  } finally {
    if (seq === listToken) loading.value = false;
  }
}

async function loadMore() {
  if (loading.value || loadingMore.value || !hasMore.value) return;
  const last = entries.value[entries.value.length - 1];
  if (!last) return;
  const seq = listToken;
  loadingMore.value = true;
  try {
    const list = await runWithAuth((c) => svnLog(path.value, { limit: PAGE, before: last.revision, ...query() }, c));
    if (seq !== listToken) return;
    const seen = new Set(entries.value.map((e) => e.revision));
    entries.value = [...entries.value, ...list.filter((e) => !seen.has(e.revision))];
    hasMore.value = list.length >= PAGE;
    rememberAuthors(list);
  } catch (e) {
    if (seq !== listToken) return;
    hasMore.value = false;
    error.value = entries.value.length ? null : toCommandError(e);
  } finally {
    if (seq === listToken) loadingMore.value = false;
  }
}
/** 一页填不满列表时不会触发滚动，补一次检查，接着加载。 */
function fillIfShort() {
  const el = listEl.value;
  if (!el || search.active || loading.value || loadingMore.value || !hasMore.value) return;
  if (el.scrollHeight <= el.clientHeight + 80) void loadMore();
}
watch([entries, loadingMore], () => void nextTick(fillIfShort));
function onScroll() {
  const el = listEl.value;
  if (el && el.scrollHeight - el.scrollTop - el.clientHeight <= 80) {
    if (search.active) search.loadMore();
    else void loadMore();
  }
}

/** 服务器上的新提交：工作副本落后时总在列表顶部。 */
const incCount = computed(() => (path.value ? wc.snap(path.value)?.incoming?.count ?? ws.currentMeta?.incoming ?? 0 : 0));
async function loadIncoming() {
  const seq = ++incToken;
  if (!path.value || (!incCount.value && !wantIncoming.value)) {
    incEntries.value = [];
    return;
  }
  try {
    const list = await runWithAuth((c) => svnIncomingLog(path.value, target.value || null, c));
    if (seq !== incToken) return;
    incEntries.value = list;
    if (wantIncoming.value && !autoPickedIncoming && list.length) {
      autoPickedIncoming = true;
      const asked = list.find((e) => String(e.revision) === route.query.incoming);
      selectRevision((asked ?? list[0]).revision);
      if (route.query.at) void flashRow((asked ?? list[0]).revision);
    }
  } catch {
    if (seq === incToken) incEntries.value = [];
  }
}
/** 从通知跳过来：滚到那一条，边框亮一下。 */
async function flashRow(rev: number) {
  await nextTick();
  const el = listEl.value?.querySelector<HTMLElement>(`[data-rev="${rev}"]`);
  el?.scrollIntoView({ block: "nearest" });
  el?.classList.add("h2-flash");
  window.setTimeout(() => el?.classList.remove("h2-flash"), 600);
}
// 已经在历史页时再点一条通知：重新取、重新选。
watch(
  () => route.query.at,
  (at) => {
    if (!at) return;
    autoPickedIncoming = false;
    void loadIncoming();
  },
);
/** 时间筛选（最近 N 天或日期范围，按当地日期）同样作用在服务器上的新提交。 */
function inTimeFilter(date: string): boolean {
  const t = new Date(date).getTime();
  if (Number.isNaN(t)) return true;
  if (hs.days === DAYS_RANGE) {
    if (hs.from && t < new Date(`${hs.from}T00:00:00`).getTime()) return false;
    if (hs.to && t >= new Date(`${hs.to}T00:00:00`).getTime() + 86_400_000) return false;
    return true;
  }
  return !hs.days || t >= Date.now() - hs.days * 86_400_000;
}
/** 搜索、作者和时间筛选同样作用在服务器上的新提交；路径筛选在取新提交时已经带上。 */
const incShown = computed(() => {
  const q = hs.search.trim().toLowerCase();
  const rn = /^r?(\d+)$/i.exec(q);
  return incEntries.value.filter(
    (e) => (!hs.author || e.author === hs.author) && inTimeFilter(e.date) && (!q || e.message.toLowerCase().includes(q) || (rn ? String(e.revision) === rn[1] : false)),
  );
});
const incHead = computed(() => incEntries.value.reduce((n, e) => Math.max(n, e.revision), 0));
const incOn = computed(() => incShown.value.length > 0 && !viewing.value);
/** 「已在本地」分区：日志从服务器最新版查起，上面分区里已经列出的版本这里不再列。 */
const localEntries = computed(() => {
  if (!incOn.value) return entries.value;
  const above = new Set(incShown.value.map((e) => e.revision));
  return entries.value.filter((e) => !above.has(e.revision));
});
const listRows = computed(() => (incOn.value ? [...incShown.value, ...localEntries.value] : entries.value));
const localBase = computed(() => localEntries.value[0]?.revision ?? null);

// ---- filters ----
const searchText = ref(hs.search);
let debounce = 0;
watch(() => [viewing.value?.url, path.value], () => void loadEligible(), { immediate: true });
onBeforeUnmount(() => (br.histView = null));
watch(searchText, (v) => {
  window.clearTimeout(debounce);
  debounce = window.setTimeout(() => (hs.search = v), 300);
});
watch(
  () => hs.search,
  (v) => {
    if (v !== searchText.value) searchText.value = v;
  },
);
onBeforeUnmount(() => {
  window.clearTimeout(debounce);
  window.clearTimeout(noteTimer);
});

const dayOptions = [
  { value: 7, get label() { return t("最近 7 天"); } },
  { value: 30, get label() { return t("最近 30 天"); } },
  { value: 90, get label() { return t("最近 90 天"); } },
  { value: 0, get label() { return t("全部时间"); } },
];
const rangeText = computed(() => (hs.from && hs.to ? t("{from} 至 {to}", { from: hs.from, to: hs.to }) : hs.from ? t("{from} 起", { from: hs.from }) : t("{to} 以前", { to: hs.to ?? "" })));
const dayLabel = computed(() => (hs.days === DAYS_RANGE ? rangeText.value : dayOptions.find((o) => o.value === hs.days)?.label ?? t("最近 {days} 天", { days: hs.days })));
const timeItems = computed<FilterItem[]>(() => [
  ...dayOptions.map((o) => ({ value: o.value, label: o.label })),
  { type: "sep" },
  { value: DAYS_RANGE, label: t("指定日期范围…"), icon: Calendar },
]);
// 指定日期范围：菜单里换成两个日期输入，点「应用」才生效。
const draftFrom = ref("");
const draftTo = ref("");
const today = () => {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};
const draftOk = computed(() => (!!draftFrom.value || !!draftTo.value) && (!draftFrom.value || !draftTo.value || draftFrom.value <= draftTo.value));
function onTimePick(v: string | number) {
  if (v === DAYS_RANGE) {
    draftFrom.value = hs.days === DAYS_RANGE ? hs.from : "";
    draftTo.value = hs.days === DAYS_RANGE ? hs.to : "";
  } else hs.days = Number(v);
}
function applyRange(close: () => void) {
  if (!draftOk.value) return;
  hs.from = draftFrom.value;
  hs.to = draftTo.value;
  hs.days = DAYS_RANGE;
  close();
}
const authorItems = computed<FilterItem[]>(() => [
  { value: "", label: t("全部作者") },
  ...(authors.value.length ? [{ type: "sep" } as FilterItem] : []),
  ...authors.value.map((a) => ({ value: a, label: a, sub: t("{n} 次提交", { n: authorCounts.value[a] }) })),
  ...(authors.value.length ? [{ type: "sep" } as FilterItem, { type: "h", label: t("按已加载的 {n} 条提交统计", { n: loadedCount.value }) } as FilterItem] : []),
]);
const authorLabel = computed(() => hs.author || (narrow.value ? t("作者") : t("全部作者")));
const filtersActive = computed(() => !!hs.search.trim() || !!hs.author || hs.days !== DEFAULT_DAYS);
function resetFilters() {
  window.clearTimeout(debounce);
  hs.resetFilters();
  searchText.value = "";
}

const selectedFilePath = computed(() => (hs.file && !hs.file.startsWith("/") && hs.file !== "." ? hs.file : ""));
const pathItems = computed<FilterItem[]>(() => [
  { type: "h", label: t("查看哪个路径的历史") },
  { value: "wc", icon: Folder, label: wcPathLabel.value, mono: true, sub: t("当前工作副本") },
  ...(selectedFilePath.value ? [{ value: "file", icon: FileIcon, label: splitPath(selectedFilePath.value).name, mono: true, sub: t("当前选中的文件") } as FilterItem] : []),
  { type: "sep" },
  { value: "branch", icon: GitBranchPlus, label: t("看其他分支或标签的历史…") },
  { value: "pick-file", icon: FolderOpen, label: t("选择其他文件…") },
  { value: "pick-dir", icon: FolderOpen, label: t("选择其他文件夹…") },
]);
const pathSelected = computed(() => (!target.value ? "wc" : target.value === selectedFilePath.value ? "file" : null));
const pathLabel = computed(() => (target.value ? middleEllipsis(target.value, narrow.value ? 24 : 40) : wcPathLabel.value));

function setTarget(p: string) {
  void router.replace(p ? { name: "history", query: { path: p } } : { name: "history" });
}
async function pickPath(directory: boolean) {
  const picked = await openDialog({ directory, defaultPath: path.value, title: directory ? t("选择要查看历史的文件夹") : t("选择要查看历史的文件") });
  const abs = Array.isArray(picked) ? picked[0] : picked;
  if (!abs) return;
  const norm = (s: string) => s.replace(/\\/g, "/").replace(/\/+$/, "");
  const root = norm(path.value);
  const p = norm(abs);
  if (p === root) return setTarget("");
  if (!p.startsWith(`${root}/`)) return showNote(() => t("所选路径不在当前工作副本里"));
  setTarget(p.slice(root.length + 1));
}
function onPathPick(v: string | number) {
  if (v === "wc") setTarget("");
  else if (v === "file") setTarget(selectedFilePath.value);
  else if (v === "branch") br.openMenu(document.querySelector(".h2-bar [aria-haspopup]") ?? document.querySelector(".h2-field"), "history");
  else if (v === "pick-file") void pickPath(false);
  else if (v === "pick-dir") void pickPath(true);
}

watch(
  () => [path.value, target.value, listSearch.value, hs.author, hs.days, hs.from, hs.to, viewing.value?.url],
  (now, old) => {
    if (old && now[0] !== old[0]) {
      hs.resetSelection();
      authorCounts.value = {};
      pinned.value = null;
      autoPickedIncoming = false;
      // A path belongs to one working copy: drop it, the route change loads the full history.
      if (target.value) {
        setTarget("");
        return;
      }
    }
    if (old && now[1] !== old[1]) {
      hs.resetSelection();
      pinned.value = null;
    }
    if (path.value) void loadFirst();
  },
  { immediate: true },
);
// `?blame=1`（工作区「逐行追溯」）：直接打开逐行追溯页签。
watch(
  () => [route.query.blame, target.value],
  () => {
    if (route.query.blame === "1" && target.value) hs.mode = "blame";
  },
  { immediate: true },
);
watch(() => [path.value, target.value, incCount.value, wantIncoming.value], () => void loadIncoming(), { immediate: true });

// ---- selection ----
const current = computed<SvnLogEntry | null>(
  () =>
    entries.value.find((e) => e.revision === hs.selected) ??
    incEntries.value.find((e) => e.revision === hs.selected) ??
    search.hits.find((e) => e.revision === hs.selected) ??
    (pinned.value?.revision === hs.selected ? pinned.value : null),
);
const currentIsIncoming = computed(() => !!current.value && incEntries.value.some((e) => e.revision === current.value!.revision));
function selectRevision(rev: number | null) {
  // 再点已选中的版本不清掉选中的文件（文件列表不会重新加载，清掉就空了）。
  if (hs.selected !== rev) hs.file = null;
  hs.selected = rev;
  pinned.value = null;
  if (!viewing.value) pinnedBase.value = null;
}
async function jumpTo(rev: number) {
  hs.mode = "diff";
  if (entries.value.some((e) => e.revision === rev)) {
    selectRevision(rev);
    await nextTick();
    listEl.value?.querySelector(`[data-rev="${rev}"]`)?.scrollIntoView({ block: "nearest" });
    return;
  }
  try {
    const list = await runWithAuth((c) => svnLog(path.value, { limit: 1, before: rev + 1 }, c));
    if (list[0]?.revision === rev) {
      pinned.value = list[0];
      hs.selected = rev;
      hs.file = null;
    }
  } catch {
    /* stays on the current revision */
  }
}
function onListKey(e: KeyboardEvent) {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  const all = search.active ? [...search.shown] : listRows.value;
  if (!all.length) return;
  e.preventDefault();
  const i = all.findIndex((x) => x.revision === hs.selected);
  const next = all[Math.min(all.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))];
  selectRevision(next.revision);
  void nextTick(() => {
    const el = listEl.value?.querySelector<HTMLElement>(`[data-rev="${next.revision}"]`);
    el?.scrollIntoView({ block: "nearest" });
    el?.focus({ preventScroll: true });
  });
}

// ---- files of the revision ----
const files = ref<RevisionFile[]>([]);
const filesLoading = ref(false);
const filesError = ref<CommandError | null>(null);
let filesToken = 0;
watch(
  () => [hs.selected, path.value, baseUrl.value],
  async () => {
    const rev = hs.selected;
    files.value = [];
    filesError.value = null;
    if (rev == null || !path.value) return;
    const seq = ++filesToken;
    filesLoading.value = true;
    try {
      const list = await runWithAuth((c) => svnRevisionFiles(path.value, rev, c, baseUrl.value));
      if (seq !== filesToken) return;
      files.value = list.filter((f) => f.kind !== "dir");
      if (!files.value.some((f) => f.path === hs.file)) hs.file = files.value[0]?.path ?? null;
      dirOnly.value = files.value.length === 0 && list.length > 0 && list.every((f) => f.action === "A");
    } catch (e) {
      if (seq !== filesToken) return;
      filesError.value = toCommandError(e);
    } finally {
      if (seq === filesToken) filesLoading.value = false;
    }
  },
  { immediate: true },
);
/** 这次提交只新增了目录（创建分支或标签）。 */
const dirOnly = ref(false);
const curFile = computed(() => files.value.find((f) => f.path === hs.file) ?? null);
/** 创建分支或标签的提交：「trunk@2470」。 */
const copiedFrom = computed(() => {
  const p = current.value?.changed_paths.find((x) => x.copyfrom_path && x.copyfrom_rev != null);
  if (!p) return "";
  // 仓库里的路径只留 trunk / branches/x / tags/x 起的部分，和路径筛选里的写法一致
  const m = p.copyfrom_path!.match(/\/((?:trunk|branches\/[^/]+|tags\/[^/]+)(?:\/.*)?)$/);
  return `${m ? m[1] : p.copyfrom_path!.replace(/^\/+/, "")}@${p.copyfrom_rev}`;
});

function onFileMenu(e: MouseEvent, file: string, action?: string) {
  if (hs.file !== file && files.value.some((f) => f.path === file)) hs.file = file;
  if (file === ".") return;
  openContextMenu(e, () => fileMenuItems({ path: file, action: action ?? "M" }));
}
const badgeOf = (action: string) => (["A", "M", "D", "C"].includes(action) ? action : "M");
const ACTION_NAME: Record<string, string> = { get A() { return t("新增"); }, get M() { return t("修改"); }, get D() { return t("删除"); }, get C() { return t("冲突"); } };

// ---- blame ----
const blame = ref<BlameLine[]>([]);
const blameLoading = ref(false);
const blameError = ref<CommandError | null>(null);
let blameToken = 0;
watch(
  () => [hs.mode, hs.file, hs.selected, baseUrl.value],
  async () => {
    if (hs.mode !== "blame" || !hs.file || hs.selected == null) return;
    const seq = ++blameToken;
    blameLoading.value = true;
    blameError.value = null;
    blame.value = [];
    try {
      const rev = hs.selected;
      const file = hs.file;
      const lines = await runWithAuth((c) => svnBlame(path.value, file, rev, c, baseUrl.value));
      if (seq === blameToken) blame.value = lines;
    } catch (e) {
      if (seq === blameToken) blameError.value = toCommandError(e);
    } finally {
      if (seq === blameToken) blameLoading.value = false;
    }
  },
  { immediate: true },
);
const blameDir = computed(() => {
  const dir = hs.file ? splitPath(hs.file).dir.replace(/\/$/, "") : "";
  return `${wcPathLabel.value.replace(/\/$/, "")}${dir ? `/${dir}` : ""}`;
});

// ---- diff header ----
const curDiff = ref<DiffFile | null>(null);
const diffStat = computed(() => (curDiff.value && !curDiff.value.binary && curDiff.value.too_large == null ? curDiff.value : null));
watch(() => [hs.file, hs.selected], () => (curDiff.value = null));

// ---- detail header ----
const hueOf = (name: string) => {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) % 360;
  return h;
};
const fileCount = (e: SvnLogEntry) => {
  const n = e.changed_paths.filter((p) => p.kind !== "dir").length;
  return n || e.changed_paths.length;
};

// ---- 提交之后：多选、撤销、比较、恢复、更新到这个版本 ----
/** 工作副本现在的版本。 */
const wcRev = computed(() => (path.value ? wc.snap(path.value)?.revision ?? ws.current?.revision ?? null : null));
/** 在选的提交（⌘ / Ctrl + 点击、勾选框、Shift 连选）；按版本号从大到小。 */
const chosen = ref<number[]>([]);
let chosenAnchor: number | null = null;
const allRows = computed(() => (search.active ? search.shown : listRows.value));
const entryOf = (rev: number) => allRows.value.find((e) => e.revision === rev) ?? pinned.value ?? null;
const notLocal = (rev: number) => incEntries.value.some((e) => e.revision === rev) || (wcRev.value !== null && rev > wcRev.value);
/** 创建分支 / 标签的提交：只有一条带来源的目录新增。 */
const isBranchMake = (e: SvnLogEntry) => e.changed_paths.length === 1 && e.changed_paths[0].kind === "dir" && e.changed_paths[0].action === "A" && !!e.changed_paths[0].copyfrom_path;
function revertWhy(rev: number): string {
  if (notLocal(rev)) return t("还没更新到本地，先更新到 r{rev}", { rev: incHead.value || rev });
  const e = entryOf(rev);
  if (e && isBranchMake(e)) return t("这是创建分支的提交，不能撤销");
  return "";
}
const canMulti = computed(() => !viewing.value);
/** 只看一个文件的历史：选择条只有「比较」，没有「撤销」。 */
const targetKind = ref<"file" | "dir" | "">("");
watch(
  () => [path.value, target.value],
  async () => {
    targetKind.value = "";
    if (!path.value || !target.value) return;
    try {
      const info = await svnInfo(`${path.value}/${target.value}`);
      targetKind.value = info.node_kind === "dir" ? "dir" : "file";
    } catch {
      targetKind.value = "file";
    }
  },
  { immediate: true },
);
const fileMode = computed(() => !!target.value && targetKind.value === "file");
function toggleChosen(rev: number, range = false) {
  if (range && chosenAnchor !== null) {
    const list = allRows.value.map((e) => e.revision);
    const a = list.indexOf(chosenAnchor);
    const b = list.indexOf(rev);
    if (a >= 0 && b >= 0) {
      const [lo, hi] = a < b ? [a, b] : [b, a];
      chosen.value = [...new Set([...chosen.value, ...list.slice(lo, hi + 1)])].sort((x, y) => y - x);
      return;
    }
  }
  chosen.value = chosen.value.includes(rev) ? chosen.value.filter((r) => r !== rev) : [...chosen.value, rev].sort((x, y) => y - x);
  chosenAnchor = rev;
  if (chosen.value.includes(rev)) selectRevision(rev);
}
function onRowClick(e: MouseEvent, rev: number) {
  if (canMulti.value && (e.shiftKey || e.metaKey || e.ctrlKey || chosen.value.length)) {
    e.preventDefault();
    toggleChosen(rev, e.shiftKey);
    return;
  }
  chosenAnchor = rev;
  selectRevision(rev);
}
const chosenWhy = computed(() => (chosen.value.some(notLocal) ? t("选中的提交里有还没更新到本地的，先更新") : chosen.value.some((r) => { const e = entryOf(r); return !!e && isBranchMake(e); }) ? t("选中的提交里有创建分支的，不能撤销") : ""));
function openCompare(a: number, b: number | "WORKING", o: { file?: string } = {}) {
  const side = (r: number | "WORKING") => {
    const e = typeof r === "number" ? entryOf(r) : null;
    return { rev: r, author: e?.author ?? "", date: e?.date ?? "" };
  };
  void cmp.open(side(a), side(b), o);
}
function compareChosen() {
  if (chosen.value.length !== 2) return;
  const [hi, lo] = chosen.value;
  openCompare(lo, hi, fileMode.value ? { file: target.value } : {});
  chosen.value = [];
}
function revertChosen() {
  if (!chosen.value.length || chosenWhy.value) return;
  void rv.open([...chosen.value]);
}
const whoOf = (rev: number) => {
  const e = entryOf(rev);
  return e ? clauses([e.author, relativeDateTime(e.date)]) : "";
};
function revertMenuItem(rev: number): ContextMenuItem {
  const why = revertWhy(rev);
  return { label: t("撤销这次提交…"), icon: Undo2, sub: why || t("反着改一遍，结果先留在本地"), disabled: !!why, run: () => void rv.open([rev]) };
}
function rowMenu(e: MouseEvent, rev: number) {
  if (!canMulti.value) return;
  if (chosen.value.length > 1 && chosen.value.includes(rev)) {
    openContextMenu(e, () => {
      const items: ContextMenuItem[] = [];
      if (!fileMode.value) items.push({ label: t("撤销这 {n} 个提交…", { n: chosen.value.length }), icon: Undo2, sub: chosenWhy.value || t("反着改一遍，结果先留在本地"), disabled: !!chosenWhy.value, run: revertChosen });
      if (chosen.value.length === 2) items.push({ label: t("比较 r{a} 和 r{b}", { a: chosen.value[1], b: chosen.value[0] }), icon: GitCompareArrows, run: compareChosen });
      return items;
    });
    return;
  }
  openContextMenu(e, () => {
    const items: ContextMenuItem[] = [];
    if (!fileMode.value) items.push(revertMenuItem(rev));
    items.push({ label: t("和工作副本比较"), icon: GitCompareArrows, disabled: notLocal(rev), sepBefore: items.length > 0, run: () => openCompare(rev, "WORKING", fileMode.value ? { file: target.value } : {}) });
    items.push(updateMenuItem(rev));
    items.push(exportRevItem(rev));
    return items;
  });
}
function updateMenuItem(rev: number): ContextMenuItem {
  const here = wcRev.value === rev;
  return { label: t("把工作副本更新到这个版本…"), icon: Pin, sub: here ? t("工作副本就在 r{rev}", { rev }) : undefined, disabled: here, run: () => void upto.openDialog(rev) };
}
const fileOfRepo = (p: string) => (p.startsWith("/") || p === "." ? "" : p);
function fileMenuItems(f: { path: string; action: string }): ContextMenuItem[] {
  const rev = current.value?.revision ?? 0;
  const rel = fileOfRepo(f.path);
  if (f.path === ".") return [];
  const del = f.action === "D";
  const openItem: ContextMenuItem = { label: t("用默认程序打开"), icon: ExternalLink, sub: del ? t("删除前 r{rev} 的内容", { rev: rev - 1 }) : t("r{rev} 时的临时副本", { rev }), run: () => void openAt(f.path, del ? rev - 1 : rev) };
  // Paths outside the working copy, or of another branch's history, have nothing to restore or compare here.
  if (!rel || viewing.value) return [openItem];
  const items: ContextMenuItem[] = [
    openItem,
    del
      ? { label: t("恢复这个文件…"), icon: FileClock, sub: t("用删除前 r{rev} 的内容，作为新增文件加回来", { rev: rev - 1 }), disabled: notLocal(rev), run: () => void rs.open(rel, rev - 1, whoOf(rev - 1)) }
      : { label: t("把这个文件恢复成 r{rev} 的样子…", { rev }), icon: FileClock, sub: t("用这个版本的内容覆盖工作副本里的文件"), disabled: notLocal(rev), run: () => void rs.open(rel, rev, whoOf(rev)) },
    { label: t("和工作副本比较这个文件"), icon: GitCompareArrows, disabled: del || notLocal(rev), run: () => openCompare(rev, "WORKING", { file: rel }) },
    { label: t("查看这个文件的历史"), icon: History, disabled: del, run: () => setTarget(rel) },
    { label: t("复制路径"), icon: Copy, run: () => void copyText(rel) },
  ];
  return items;
}
const openStore = useOpenFileStore();
const pod = usePodStore();
/** A file of a revision: paths are relative to the history's address, or from the repository root when they start with "/". */
async function openAt(file: string, rev: number) {
  const name = splitPath(file).name;
  try {
    const info = file.startsWith("/") || !baseUrl.value ? await svnInfo(path.value) : null;
    const url = file.startsWith("/") ? urlOf(info!.repository_root, file.slice(1)) : urlOf(baseUrl.value ?? info!.url, file);
    await openStore.open([{ name, url, rev }]);
  } catch (e) {
    pod.result({ wcPath: null, tone: "err", title: () => t("没能打开 {name}", { name }), sub: toCommandError(e).message.split("\n")[0], persistent: true });
  }
}
function onFileAct(e: MouseEvent, f: { path: string; action: string }) {
  hs.file = f.path;
  openContextMenuAt(e.currentTarget as HTMLElement, () => fileMenuItems(f));
}
function savePatchItem(rev: number): ContextMenuItem {
  const e = current.value;
  return {
    label: t("保存为补丁…"),
    icon: FileDown,
    sub: t("这次提交的改动写成 .patch 文件"),
    disabled: !!baseUrl.value,
    run: () =>
      void pt.openSave({
        kind: "rev",
        source: { revision: rev, ...(fileMode.value ? { targets: [target.value] } : {}) },
        label: `r${rev}`,
        desc: t("「{message}」的改动写成补丁文件。可以打到别的分支上，或者发给别人。", { message: (e?.message ?? "").split("\n")[0] }),
        defaultName: `${ws.current?.name ?? "repo"}-r${rev}.patch`,
      }),
  };
}
/** 「导出这个版本…」：那个版本时的全部文件（或当前看的那个文件），写到本地的一个文件夹，不是工作副本。 */
function exportRevItem(rev: number): ContextMenuItem {
  const base = (viewing.value?.url ?? ws.current?.url ?? "").replace(/\/+$/, "");
  const file = fileMode.value && !!target.value;
  return {
    label: t("导出这个版本…"),
    icon: FileDown,
    sub: file ? t("r{rev} 时的这个文件，不是工作副本", { rev }) : t("r{rev} 时的全部文件，不是工作副本", { rev }),
    disabled: !base,
    run: () =>
      repo.openDialog({
        kind: "export",
        url: file ? `${base}/${target.value.split("/").map(encodeURIComponent).join("/")}` : base,
        file: file && targetKind.value !== "dir",
        name: file ? splitPath(target.value).name : (ws.current?.name ?? "export"),
        rev,
        fromHistory: `r${rev}`,
      }),
  };
}
function detailMore(e: MouseEvent) {
  const rev = current.value?.revision;
  if (rev == null) return;
  openContextMenuAt(e.currentTarget as HTMLElement, () => {
    const items: ContextMenuItem[] = [updateMenuItem(rev), savePatchItem(rev), exportRevItem(rev), { label: t("和工作副本比较"), icon: GitCompareArrows, disabled: notLocal(rev), run: () => openCompare(rev, "WORKING", fileMode.value ? { file: target.value } : {}) }];
    if (targetKind.value === "dir" && target.value) {
      items.splice(1, 0, { label: t("把 {name} 恢复成 r{rev} 的样子…", { name: splitPath(target.value).name, rev }), icon: FileClock, disabled: notLocal(rev), sepBefore: true, run: () => void rs.open(target.value, rev, whoOf(rev)) });
    }
    return items;
  });
}
function restoreFileVersion() {
  const rev = current.value?.revision;
  if (rev == null || !target.value) return;
  void rs.open(target.value, rev, whoOf(rev));
}
watch(
  () => [path.value, target.value, viewing.value?.url],
  () => {
    chosen.value = [];
    chosenAnchor = null;
  },
);
/** Esc：退出比较（比较视图自己处理）→ 退出多选。 */
function onPageKey(e: KeyboardEvent) {
  if (e.key !== "Escape" || cmp.st.open || !chosen.value.length || document.querySelector(".dlg-root")) return;
  chosen.value = [];
}
onMounted(() => window.addEventListener("keydown", onPageKey));
onBeforeUnmount(() => window.removeEventListener("keydown", onPageKey));
onBeforeUnmount(() => cmp.close());

async function update() {
  const before = wc.updateResult;
  await upto.updateLatest();
  if (wc.updateResult && wc.updateResult !== before) void router.replace("/workspace");
}
// 「你也改过 N 个」：有新提交时静默读一次更新预告
watch(() => [path.value, incCount.value] as const, ([p, n]) => { if (p && n) void upf.loadOverlap(p); }, { immediate: true });
const bothTotal = computed(() => upf.overlapTotal(path.value) || upf.bothOf(path.value));
const modeOptions = [
  { value: "diff" as const, get label() { return t("修订详情"); } },
  { value: "blame" as const, get label() { return t("逐行追溯"); } },
];
const skeletonRows = [[92, 64], [84, 58], [88, 70], [80, 52], [92, 66], [86, 60]];
</script>

<template>
  <CompareView v-if="cmp.st.open" />
  <div v-if="!cmp.st.open" class="h2-bar">
    <h1>{{ t("历史") }}</h1>
    <Seg v-if="!fmtIssue && !viewing && !target" class="h2-vsw" :model-value="tls.on ? 'timeline' : 'list'" :options="[{ value: 'list', label: t('列表') }, { value: 'timeline', label: t('时间线') }]" :aria-label="t('历史的显示方式')" @update:model-value="setView($event as 'list' | 'timeline')" />
    <span v-if="subText" class="h2-sub" :title="ws.current?.url ?? undefined">{{ subText }}</span>
    <span class="h2-sp" />
    <label v-if="!fmtIssue" :class="['h2-field', 'ah-field', { filled: searchText }]">
      <Search class="ic" aria-hidden="true" />
      <input id="h2-search" v-model="searchText" type="text" :placeholder="t('搜索说明、作者、路径或版本号')" />
      <button v-if="searchText" type="button" class="h2-clr" :aria-label="t('清除')" :title="t('清除')" @click="searchText = ''"><X class="ic" /></button>
    </label>
    <span v-if="!fmtIssue" class="ah-cwrap">
      <button type="button" :class="['btn', 'gbtn', 'ic', 'ah-cchip', cacheBusy ? 'run' : cacheOn ? 'on' : 'off', { on2: cacheOpen }]" :title="cacheBusy ? t('正在缓存历史') : cacheOn ? t('历史已缓存，搜索在本机完成') : t('历史缓存')" :aria-label="t('历史缓存')" aria-haspopup="dialog" :aria-expanded="cacheOpen" @click="cacheOpen = !cacheOpen">
        <Database class="ic" />
        <svg v-if="cacheBusy" class="ah-ring" viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="8.5" /><circle class="v" cx="10" cy="10" r="8.5" :stroke-dasharray="RING" :stroke-dashoffset="RING * (1 - cachePct)" /></svg>
        <i class="ah-cd" />
      </button>
      <Transition name="pop"><HistoryCachePop v-if="cacheOpen" :path="path" /></Transition>
    </span>
    <FilterMenu v-if="!fmtIssue && !inTimeline" :icon="target ? FileIcon : Folder" :label="pathLabel" mono :active="!!target" :items="pathItems" :selected="pathSelected" align="left" :width="300" :title="t('查看哪个路径的历史')" @pick="onPathPick" />
    <FilterMenu v-if="!fmtIssue" :icon="User" :label="authorLabel" :active="!!hs.author" :items="authorItems" :selected="hs.author" :width="200" @pick="hs.author = String($event)" />
    <FilterMenu v-if="!fmtIssue" :icon="Calendar" :label="dayLabel" :active="hs.days !== DEFAULT_DAYS" :items="timeItems" :selected="hs.days" :width="220" :panel-value="DAYS_RANGE" @pick="onTimePick">
      <template #panel="{ close, back }">
        <div class="m-h">{{ t("指定日期范围") }}</div>
        <div class="h2-range">
          <label><span>{{ t("从") }}</span><input v-model="draftFrom" class="input" type="date" :max="draftTo || today()" :aria-label="t('开始日期')" /></label>
          <label><span>{{ t("到", { ctx: "date" }) }}</span><input v-model="draftTo" class="input" type="date" :min="draftFrom || undefined" :max="today()" :aria-label="t('结束日期')" /></label>
          <div class="h2-range-n">{{ t("含这两天；只填一头就是从那天起或到那天为止") }}</div>
          <div class="h2-range-f">
            <Btn variant="ghost" size="xs" @click="back">{{ t("返回") }}</Btn>
            <Btn variant="primary" size="xs" :disabled="!draftOk" @click="applyRange(close)">{{ t("应用") }}</Btn>
          </div>
        </div>
      </template>
    </FilterMenu>
  </div>

  <div v-if="!cmp.st.open" class="h2-canvas">
    <WcFormatCard v-if="fmtIssue" :path="path" :narrow="narrow" />
    <TimelineView v-else-if="inTimeline" :path="path" @compare="(a, b, o) => openCompare(a, b, o)" @to-list="timelineToList" />
    <div v-else-if="!search.active && error && entries.length === 0" class="paper h2-paper-fill">
      <ErrorState :title="t('读取历史失败')" :detail="error.message">
        <Btn variant="primary" @click="loadFirst"><RefreshCw class="ic sm inv" />{{ t("重试") }}</Btn>
        <Btn v-if="UNREACH_RE.test(error.message)" @click="rl.open()">{{ t("修改服务器地址…") }}</Btn>
        <Btn v-if="isSshKind(error.kind)" @click="access.showSsh(error, loadFirst)">{{ t("看原因和办法") }}</Btn>
      </ErrorState>
    </div>

    <div v-else-if="!search.active && !loading && entries.length === 0 && !(incShown.length && !filtersActive)" class="paper h2-paper-fill">
      <EmptyState v-if="filtersActive" :title="t('没有匹配的提交记录')" :desc="t('当前筛选条件下未找到相关版本，可以修改关键词、切换作者或放宽时间范围。')">
        <template #icon><Search /></template>
        <Btn @click="resetFilters"><RotateCcw class="ic sm" />{{ t("重置筛选") }}</Btn>
      </EmptyState>
      <EmptyState v-else-if="target" :title="t('这个路径没有提交记录')" :desc="t('工作副本里的这个文件或文件夹还没有版本。')">
        <template #icon><Search /></template>
        <Btn @click="setTarget('')">{{ t("看整个工作副本的历史") }}</Btn>
      </EmptyState>
      <EmptyState v-else :title="t('没有提交记录')" :desc="t('这个工作副本所在的路径下还没有版本。')">
        <template #icon><History /></template>
      </EmptyState>
    </div>

    <template v-else>
      <section :class="['paper', 'h2-log', { picking: chosen.length > 0 }]" :aria-label="t('提交记录')">
        <div ref="listEl" class="h2-scroll" tabindex="-1" @scroll.passive="onScroll" @keydown="onListKey">
          <div v-if="viewing && viewRef" class="h2-pathb">
            <GitBranch class="ic" />
            <span class="t"><T k="在看 {name} 的历史"><template #name><b class="mono">{{ viewRef.full }}</b></template></T>{{ canPick ? t('，勾选版本可以合并到 {branch}', { branch: br.cur.name }) : viewing.kind === "tag" ? "" : t('，先处理本地改动才能合并') }}</span>
            <Btn variant="ghost" size="xs" icon :title="t('回到当前工作副本')" :aria-label="t('回到当前工作副本')" @click="closeViewing"><X class="ic" /></Btn>
          </div>
          <div v-if="picked.length" class="h2-ctxbar">
            <span>{{ t("已选 {n} 个版本", { n: picked.length }) }}</span><span class="grow" />
            <Btn variant="ghost" size="xs" @click="picked = []">{{ t("取消选择") }}</Btn>
            <Btn variant="primary" size="xs" @click="mergePicked"><Merge class="ic sm inv" />{{ t("合并到 {branch}…", { branch: br.cur.name }) }}</Btn>
          </div>
          <div v-if="chosen.length && canMulti" class="h2-ctxbar" role="toolbar" :aria-label="t('选中的提交')">
            <span>{{ t("已选 {n} 个版本", { n: chosen.length }) }}</span><span class="grow" />
            <Btn variant="ghost" size="xs" icon :title="t('退出多选（Esc）')" :aria-label="t('退出多选')" @click="chosen = []"><X class="ic" /></Btn>
            <Btn v-if="chosen.length === 2" variant="out" size="xs" @click="compareChosen"><GitCompareArrows class="ic sm" />{{ t("比较") }}</Btn>
            <Btn v-if="!fileMode" variant="primary" size="xs" :disabled="!!chosenWhy" :title="chosenWhy || undefined" @click="revertChosen"><Undo2 class="ic sm inv" /><span class="wide">{{ t("撤销这些提交…") }}</span></Btn>
          </div>
          <div v-if="target && !viewing" class="h2-pathb">
            <FileIcon class="ic" />
            <span class="t" :title="target"><T k="只看 {name} 的历史"><template #name><b class="mono">{{ splitPath(target).name }}</b></template></T></span>
            <Btn variant="ghost" size="xs" icon :title="t('看整个工作副本')" :aria-label="t('看整个工作副本')" @click="setTarget('')"><X class="ic" /></Btn>
          </div>
          <div v-if="note" class="h2-note" role="status">{{ readText(note) }}</div>

          <template v-if="search.active">
            <div class="ah-sh">
              <div class="ah-sum"><b>{{ searchHeadline }}</b><span class="muted">{{ searchScope }}</span></div>
              <Seg :options="FIELDS" :model-value="search.field" @update:model-value="search.field = $event" />
              <ProgressBar v-if="search.progress != null" class="thin" :value="search.progress" />
            </div>
            <div class="ah-res">
              <HistoryCacheOffer v-if="showOffer" :path="path" :head-rev="headRev" />
              <div v-if="search.jump" class="ah-jump" role="button" tabindex="0" @click="jumpRoot(search.jump)" @keydown.enter.prevent="jumpRoot(search.jump)"><Hash />{{ t("跳到 r{rev}", { rev: search.jump }) }}<span class="muted">{{ t("这个版本不在当前目录的历史里") }}</span></div>
              <div v-for="e in search.shown" :key="e.revision" :data-rev="e.revision" :class="['h2-lg', { sel: e.revision === hs.selected, picked: chosen.includes(e.revision) }]" tabindex="0" @click="onRowClick($event, e.revision)" @contextmenu="rowMenu($event, e.revision)" @keydown.enter.prevent="selectRevision(e.revision)" @keydown.space.prevent="selectRevision(e.revision)">
                <span class="rv">
                  <span v-if="canMulti" :class="['cbx', { on: chosen.includes(e.revision) }]" role="checkbox" :aria-checked="chosen.includes(e.revision)" :aria-label="t('选中这个版本')" @click.stop="toggleChosen(e.revision, $event.shiftKey)"><Check v-if="chosen.includes(e.revision)" class="ic" /></span>
                  <mark v-if="e.matched.includes('revision')">r{{ e.revision }}</mark><template v-else>r{{ e.revision }}</template>
                </span>
                <div style="min-width: 0">
                  <div class="m"><IssueText :text="e.message" :path="path" :query="e.matched.includes('message') ? search.query : ''" /></div>
                  <div class="w">
                    <span><template v-for="(sg, i) in mark(e.author, e.matched.includes('author'))" :key="i"><mark v-if="sg.hit">{{ sg.text }}</mark><template v-else>{{ sg.text }}</template></template></span>
                    <span>{{ shortDateTime(e.date) }}</span><span>{{ t("{n} 个文件", { n: fileCount(e) }) }}</span>
                  </div>
                  <div v-if="pathHit(e)" class="ah-mp"><FileIcon /><span class="mono">&lrm;<template v-for="(sg, i) in mark(pathHit(e), true)" :key="i"><mark v-if="sg.hit">{{ sg.text }}</mark><template v-else>{{ sg.text }}</template></template>&lrm;</span></div>
                </div>
              </div>
              <template v-if="search.phase === 'loading' || search.phase === 'more'">
                <div v-for="i in 2" :key="`sk${i}`" class="h2-lg sk-row" aria-hidden="true">
                  <span class="rv"><Skeleton :w="40" /></span>
                  <div><div class="sk-m"><Skeleton :w="i === 1 ? '80%' : '66%'" :h="12" /></div><div class="sk-w"><Skeleton :w="44" :h="9" class="soft" /><Skeleton :w="68" :h="9" class="soft" /><Skeleton :w="46" :h="9" class="soft" /></div></div>
                </div>
              </template>
              <div v-else-if="search.phase === 'error' && search.error" class="ah-out err"><span>{{ search.error.message.split("\n")[0] }}</span><Btn variant="out" size="xs" @click="search.run()">{{ t("重试") }}</Btn></div>
              <div v-else-if="!search.shown.length && !search.jump" class="ah-empty">
                <Search class="ic" />
                <h4>{{ t("没有匹配“{q}”的提交", { q: search.query }) }}</h4>
                <p>{{ t("搜的是{fields}。", { fields: search.field === "all" ? t('说明、作者、路径和版本号') : FIELDS.find((f) => f.value === search.field)?.label ?? "" }) }}{{ search.field !== "all" ? t('可以换成「全部」再找。') : t('换个关键词，或者放宽时间范围。') }}</p>
                <Btn v-if="search.field !== 'all'" variant="out" size="sm" @click="search.field = 'all'">{{ t("在全部里找") }}</Btn>
              </div>
              <div v-if="outsideShown && search.phase === 'done'" class="ah-out"><span>{{ t("最近 {days} 天之外还有 {n} 个", { days: hs.days, n: search.outside }) }}</span><Btn variant="out" size="xs" @click="widenTime">{{ t("在全部时间里看") }}</Btn></div>
              <div v-else-if="search.phase === 'done' && search.hasMore" class="h2-more">{{ t("滚动加载更多结果") }}</div>
            </div>
          </template>
          <template v-else-if="loading">
            <div v-for="(w, i) in skeletonRows" :key="i" class="h2-lg sk-row" aria-hidden="true">
              <span class="rv"><Skeleton :w="40" /></span>
              <div><div class="sk-m"><Skeleton :w="`${w[0]}%`" :h="12" /></div><div class="sk-w"><Skeleton :w="44" :h="9" class="soft" /><Skeleton :w="68" :h="9" class="soft" /><Skeleton :w="46" :h="9" class="soft" /></div></div>
            </div>
          </template>
          <template v-else>
            <template v-if="incOn">
              <div :class="['h2-inc-h', { 'pin-h': upto.pinnedCur }]">
                <span v-if="upto.pinnedCur"><Pin class="ic" />{{ t("停在 r{rev} 之后的提交", { rev: upto.pinnedCur }) }}</span><span v-else><ArrowDownToLine class="ic" />{{ t("服务器上的新提交") }}</span><span class="ct">{{ incShown.length }}</span>
                <button v-if="bothTotal && !upto.pinnedCur" type="button" class="btn xs upf-ih" :title="t('服务器上的新版本改了你也改过的文件，点一下先看看')" @click="upto.updateLatest({ manual: true })"><GitCompare class="ic" />{{ t("你也改过 {n} 个", { n: bothTotal }) }}</button>
                <Btn v-if="upto.pinnedCur" variant="primary" size="xs" :loading="updating" @click="upto.backToLatest()">{{ t("回到最新") }}</Btn>
                <Btn v-else variant="primary" size="xs" :loading="updating" @click="update">{{ t("更新到 r{rev}", { rev: incHead }) }}</Btn>
              </div>
              <div v-for="e in incShown" :key="`i${e.revision}`" :data-rev="e.revision" :class="['h2-lg inc', { sel: e.revision === hs.selected, picked: chosen.includes(e.revision) }]" tabindex="0" @click="onRowClick($event, e.revision)" @contextmenu="rowMenu($event, e.revision)" @keydown.enter.prevent="selectRevision(e.revision)" @keydown.space.prevent="selectRevision(e.revision)">
                <span class="rv"><span v-if="canMulti" :class="['cbx', { on: chosen.includes(e.revision) }]" role="checkbox" :aria-checked="chosen.includes(e.revision)" :aria-label="t('选中这个版本')" @click.stop="toggleChosen(e.revision, $event.shiftKey)"><Check v-if="chosen.includes(e.revision)" class="ic" /></span>r{{ e.revision }}</span>
                <div style="min-width: 0">
                  <div class="m"><IssueText :text="e.message" :path="path" /></div>
                  <div class="w"><span>{{ e.author }}</span><span>{{ shortDateTime(e.date) }}</span><span>{{ t("{n} 个文件", { n: fileCount(e) }) }}</span><span v-if="upf.overlapRev(path, e.revision) && !upto.pinnedCur" class="tag warn sm upf-tg">{{ t("你也改过 {n} 个", { n: upf.overlapRev(path, e.revision) }) }}</span><span v-else class="tag pri sm">{{ upto.pinnedCur ? t('不在工作副本里') : t('还没更新到本地') }}</span></div>
                </div>
              </div>
              <div class="h2-sepl" />
              <div v-if="localEntries.length || hasMore" class="h2-inc-h2">{{ localBase ? t("已在本地（r{rev} 及更早）", { rev: localBase }) : t("已在本地") }}</div>
            </template>

            <div v-for="e in localEntries" :key="e.revision" :data-rev="e.revision" :class="['h2-lg', { sel: e.revision === hs.selected, picked: chosen.includes(e.revision), 'mg-picked': picked.includes(e.revision), pickable: canPick }]" tabindex="0" @click="onRowClick($event, e.revision)" @contextmenu="rowMenu($event, e.revision)" @keydown.enter.prevent="selectRevision(e.revision)" @keydown.space.prevent="selectRevision(e.revision)">
              <span class="rv">
                <span v-if="canMulti" :class="['cbx', { on: chosen.includes(e.revision) }]" role="checkbox" :aria-checked="chosen.includes(e.revision)" :aria-label="t('选中这个版本')" @click.stop="toggleChosen(e.revision, $event.shiftKey)"><Check v-if="chosen.includes(e.revision)" class="ic" /></span>
                <span v-if="canPick" :class="['cb', { on: picked.includes(e.revision), dis: !eligible.has(e.revision) }]" role="checkbox" :aria-checked="picked.includes(e.revision)" :aria-disabled="!eligible.has(e.revision)" :title="eligible.has(e.revision) ? '' : t('已经合并过')" @click.stop="togglePick(e.revision)"><Check v-if="picked.includes(e.revision)" class="ic" /></span>
                r{{ e.revision }}
              </span>
              <div style="min-width: 0">
                <div class="m"><IssueText :text="e.message" :path="path" /></div>
                <div class="w"><span>{{ e.author }}</span><span>{{ shortDateTime(e.date) }}</span><span>{{ t("{n} 个文件", { n: fileCount(e) }) }}</span></div>
              </div>
            </div>

            <template v-if="loadingMore">
              <div class="h2-more"><RefreshCw class="ic spin" />{{ t("正在加载更早的版本…") }}</div>
              <div v-for="i in 2" :key="i" class="h2-lg sk-row" aria-hidden="true">
                <span class="rv"><Skeleton :w="40" /></span>
                <div><div class="sk-m"><Skeleton :w="i === 1 ? '80%' : '66%'" :h="12" /></div><div class="sk-w"><Skeleton :w="44" :h="9" class="soft" /><Skeleton :w="68" :h="9" class="soft" /><Skeleton :w="46" :h="9" class="soft" /></div></div>
              </div>
            </template>
            <div v-else-if="hasMore" class="h2-more">{{ t("滚动加载更早的版本") }}</div>
            <div v-else class="h2-more">{{ t("已显示全部提交记录") }}</div>
          </template>
        </div>
      </section>

      <section ref="detEl" :class="['paper', 'h2-det', { 'h2-gripping': gripping }]">
        <template v-if="current">
          <!-- 修订详情 -->
          <template v-if="hs.mode === 'diff'">
            <div class="h2-dh">
              <div class="h2-dh-top">
                <span class="r">r{{ current.revision }}</span>
                <span v-if="currentIsIncoming" class="tag pri">{{ t("还没更新到本地") }}</span>
                <span style="flex: 1" />
                <span v-if="!viewing" class="h2-det-acts">
                  <template v-if="fileMode">
                    <Btn variant="out" size="sm" :disabled="currentIsIncoming" :title="narrow ? t('恢复到这个版本') : undefined" @click="restoreFileVersion"><FileClock class="ic sm" /><template v-if="!narrow">{{ t("恢复到这个版本") }}</template></Btn>
                    <Btn variant="out" size="sm" icon :title="t('和工作副本比较')" :aria-label="t('和工作副本比较')" :disabled="currentIsIncoming" @click="openCompare(current.revision, 'WORKING', { file: target })"><GitCompareArrows class="ic" /></Btn>
                  </template>
                  <template v-else>
                    <Btn variant="out" size="sm" :disabled="!!revertWhy(current.revision)" :title="revertWhy(current.revision) || (narrow ? t('撤销这次提交') : undefined)" :aria-label="narrow ? t('撤销这次提交') : undefined" @click="rv.open([current.revision])"><Undo2 class="ic sm" /><template v-if="!narrow">{{ t("撤销这次提交") }}</template></Btn>
                    <Btn variant="out" size="sm" icon :title="t('更多')" :aria-label="t('更多')" aria-haspopup="menu" @click="detailMore"><Ellipsis class="ic" /></Btn>
                  </template>
                </span>
                <Seg :options="modeOptions" :model-value="hs.mode" @update:model-value="hs.mode = $event" />
                <DiffTools :ext="hs.file && curFile?.action !== 'D' && curDiff && !curDiff.binary ? { wcPath: path, file: hs.file, rev: current.revision } : null" />
              </div>
              <div class="h2-msg selectable"><IssueText :text="current.message" :path="path" /></div>
              <div class="h2-who">
                <span class="h2-av" :style="{ background: `oklch(var(--avatar-l) var(--avatar-c) ${hueOf(current.author)})` }">{{ current.author.slice(0, 1) }}</span>
                <span class="n">{{ current.author }}</span><span class="mono">{{ fullDateTime(current.date) }}</span><span>{{ t("{n} 个文件", { n: fileCount(current) }) }}</span>
              </div>
            </div>
            <div v-if="filesLoading" class="h2-files"><div v-for="w in [60, 48, 72]" :key="w" class="h2-tr"><Skeleton shape="sq" /><Skeleton :w="`${w}%`" /></div></div>
            <div v-else-if="filesError" class="h2-empty">{{ filesError.message }}</div>
            <template v-else-if="files.length">
              <div class="h2-files" :style="{ maxHeight: `${filesMax}px` }">
                <button v-for="f in files" :key="f.path" type="button" :class="['h2-tr', { sel: f.path === hs.file }]" :title="f.path" @click="hs.file = f.path" @contextmenu="onFileMenu($event, f.path, f.action)">
                  <span :class="['badge', badgeOf(f.action)]" :aria-label="ACTION_NAME[badgeOf(f.action)]">{{ badgeOf(f.action) }}</span>
                  <span class="p">&lrm;{{ f.path }}&lrm;</span>
                  <span v-if="currentIsIncoming && upf.overlapFile(path, f.path)" class="tag warn sm upf-tg">{{ t("你本地也改了") }}</span>
                  <FileStat v-if="f.path === hs.file && diffStat" :stat="{ added: diffStat.added, removed: diffStat.removed }" />
                  <span v-if="!viewing && fileOfRepo(f.path)" class="btn ghost hf-act" role="button" tabindex="0" :title="t('更多')" :aria-label="t('这个文件的更多操作')" aria-haspopup="menu" @click.stop="onFileAct($event, f)" @keydown.enter.stop.prevent="onFileAct($event as unknown as MouseEvent, f)"><Ellipsis class="ic" /></span>
                </button>
              </div>
              <div class="h2-grip"><div class="h2-grip-bar" :title="t('拖动调整高度，双击恢复')" @pointerdown="startFilesGrip" @dblclick="hs.setFilesRatio(null)" /></div>
              <div v-if="hs.file" class="h2-body" @contextmenu="onFileMenu($event, hs.file, curFile?.action)">
                <div v-if="curFile?.action === 'D'" class="h2-ph">
                  <FileX class="ic" />
                  <h4>{{ t("这次提交删除了这个文件") }}</h4>
                  <p>{{ diffStat && diffStat.removed ? t("删除前有 {n} 行。", { n: diffStat.removed }) : "" }}{{ t("可以在 r{rev} 的历史里看到它最后的内容。", { rev: current.revision - 1 }) }}</p>
                </div>
                <DiffPanel :class="{ 'h2-hide': curFile?.action === 'D' }" :path="path" :file="hs.file" :revision="current.revision" :base-url="baseUrl" mode="inline" @loaded="curDiff = $event" />
              </div>
            </template>
            <div v-else-if="dirOnly" class="h2-ph">
              <GitBranch class="ic" />
              <h4>{{ copiedFrom ? t('从 {name} 复制', { name: copiedFrom }) : t('创建了分支或标签') }}</h4>
              <p>{{ t("这次提交创建了分支或标签，没有改动文件内容。") }}</p>
            </div>
            <div v-else class="h2-empty">{{ t("这个版本没有可显示的文件改动") }}</div>
          </template>

          <!-- 逐行追溯 -->
          <template v-else>
            <div class="h2-bh">
              <div class="h2-dh-top">
                <div style="min-width: 0; flex: 1">
                  <div class="fn">{{ hs.file ? splitPath(hs.file).name : t('逐行追溯') }}</div>
                  <div v-if="hs.file" class="fp" :title="blameDir">{{ clauses([blameDir, `r${current.revision}`]) }}</div>
                </div>
                <Seg :options="modeOptions" :model-value="hs.mode" @update:model-value="hs.mode = $event" />
              </div>
              <div class="hint">{{ t("左侧色条越深越新；点修订号回到那次提交") }}</div>
            </div>
            <div v-if="!hs.file && !filesLoading" class="h2-empty">{{ t("这个版本没有可追溯的文件") }}</div>
            <div v-else-if="!hs.file" class="h2-blame-sk" aria-hidden="true"><div v-for="i in 20" :key="i" class="h2-bl"><span class="h2-heat sk-heat" /><span class="h2-bwho"><Skeleton :w="36" :h="9" /><Skeleton :w="40" :h="9" class="soft" /></span><span class="h2-bln"><Skeleton :w="16" :h="8" class="soft" /></span><span class="h2-bcode"><Skeleton :w="`${[60, 78, 44, 70, 52, 84, 40, 66, 58, 74, 48, 62][i % 12]}%`" :h="10" /></span></div></div>
            <div v-else-if="blameLoading" class="h2-blame-sk" aria-hidden="true"><div v-for="i in 20" :key="i" class="h2-bl"><span class="h2-heat sk-heat" /><span class="h2-bwho"><Skeleton :w="36" :h="9" /><Skeleton :w="40" :h="9" class="soft" /></span><span class="h2-bln"><Skeleton :w="16" :h="8" class="soft" /></span><span class="h2-bcode"><Skeleton :w="`${[60, 78, 44, 70, 52, 84, 40, 66, 58, 74, 48, 62][i % 12]}%`" :h="10" /></span></div></div>
            <div v-else-if="blameError" class="state-box compact">
              <div class="state-ic err"><CircleAlert class="ic lg" /></div>
              <div class="state-title">{{ blameError.kind === "binary" ? t('二进制文件，无法逐行追溯') : t('读取逐行追溯失败') }}</div>
              <pre v-if="blameError.kind !== 'binary'" class="state-code selectable">{{ blameError.message }}</pre>
            </div>
            <BlameView v-else :lines="blame" :highlight="current.revision" @jump="jumpTo" />
          </template>
        </template>
        <template v-else-if="loading && !search.active">
          <div class="h2-dh" aria-hidden="true">
            <div class="h2-dh-top"><span class="sk-r"><Skeleton :w="84" :h="16" /></span><span style="flex: 1" /><Skeleton shape="pill" :w="146" :h="28" /></div>
            <div class="h2-msg sk-msg"><Skeleton :w="`72%`" :h="12" /></div>
            <div class="h2-who"><Skeleton class="sk-av" :w="22" :h="22" /><Skeleton :w="52" :h="10" class="soft" /><Skeleton :w="96" :h="10" class="soft" /><Skeleton :w="48" :h="10" class="soft" /></div>
          </div>
          <div class="h2-files" aria-hidden="true"><div v-for="w in [60, 48, 72]" :key="w" class="h2-tr"><Skeleton shape="sq" /><Skeleton :w="`${w}%`" /></div></div>
          <div class="h2-body"><DiffSkeleton mode="inline" :rows="20" /></div>
        </template>
        <div v-else class="h2-empty">{{ t("选择一个版本查看详情") }}</div>
      </section>
    </template>
  </div>
</template>

<style>
/* English is longer than Chinese: these rules only apply to it. */
html[lang="en"] .h2-inc-h { flex-wrap: wrap; }
html[lang="en"] .h2-inc-h .btn { flex: none; white-space: nowrap; }
</style>
