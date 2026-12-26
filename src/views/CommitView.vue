<script setup lang="ts">
import { T } from "../i18n/T";
import { t, listText, clauses } from "../i18n";
import { ArrowDownToLine, Bug, Check, ChevronDown, CircleAlert, CircleCheck, Ellipsis, ExternalLink, FilePlus, FileWarning, Folder, GitCompare, GripVertical, History, Info, KeyRound, Layers, LayersPlus, Merge, Pin, RefreshCw, ShieldX, Ticket, Undo2, Upload, X } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { runWithAuth } from "../api/runWithAuth";
import { svnAdd, svnCancel, svnCommit, svnMessageHistory, svnPrecommitCheck, toCommandError } from "../api/svn";
import type { DiffFile, MessageEntry, SvnStatus } from "../api/types";
import { relativeDateTime } from "../utils/format";
import PrecommitConfirm from "../components/commit/PrecommitConfirm.vue";
import PrecommitFailed from "../components/commit/PrecommitFailed.vue";
import PrecommitReview from "../components/commit/PrecommitReview.vue";
import DiffTools from "../components/diff/DiffTools.vue";
import DiffPanel from "../components/diff/DiffPanel.vue";
import DiffSkeleton from "../components/diff/DiffSkeleton.vue";
import type { DiffLocate } from "../components/diff/rows";
import Btn from "../components/ui/Btn.vue";
import Seg from "../components/ui/Seg.vue";
import DragLayer from "../components/changelist/DragLayer.vue";
import { useClDrag } from "../components/changelist/useClDrag";
import { useOpenFileStore } from "../stores/openFile";
import { absIn } from "../utils/openCopy";
import { openContextMenu, openContextMenuAt, type ContextMenuItem } from "../composables/useContextMenu";
import MovePicker from "../components/changelist/MovePicker.vue";
import { useUptoStore } from "../stores/upto";
import { UNREACH_RE, useRelocateStore } from "../stores/relocate";
import { useRestoreStore } from "../stores/restore";
import EmptyState from "../components/ui/EmptyState.vue";
import ErrorState from "../components/ui/ErrorState.vue";
import WcFormatCard from "../components/access/WcFormatCard.vue";
import { useAccessStore } from "../stores/access";
import { useUpfStore } from "../stores/upf";
import { isSshKind, segments } from "../utils/access";
import FileStat from "../components/ui/FileStat.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import { faultText, notAllowedText } from "../utils/hookReject";
import { useMergeStore } from "../stores/merge";
import { useClStore } from "../stores/changelist";
import { useCommitStore, type PcFinding } from "../stores/commit";
import { useConflictStore } from "../stores/conflict";
import { useWsViewStore } from "../stores/wsView";
import { usePodStore } from "../stores/pod";
import { useToastStore } from "../stores/toast";
import { useSettingsStore } from "../stores/settings";
import { useWcStore } from "../stores/wc";
import { useTransferStore } from "../stores/transfer";
import { postCommitPod } from "../utils/postCommit";
import TransferList from "../components/transfer/TransferList.vue";
import TransferCard from "../components/transfer/TransferCard.vue";
import { useWorkspaceStore } from "../stores/workspace";
import { useNarrow } from "../composables/useNarrow";
import { badgeKind, categoryOf, isCommitable, splitPath, type Cat } from "../utils/wc";
import "../styles/commit.css";
import "../styles/changelist.css";
import "../styles/aftercommit.css";

/** The wide space between two fields, the same in both languages. */
const WIDE_SPACE = "\u3000"; // i18n-ignore: spacing, not text

const router = useRouter();
const ws = useWorkspaceStore();
const wc = useWcStore();
const settings = useSettingsStore();
const cs = useCommitStore();
const cl = useClStore();
const mg = useMergeStore();
const cf = useConflictStore();
const wsView = useWsViewStore();
const toast = useToastStore();
const pod = usePodStore();
const tf = useTransferStore();
const upto = useUptoStore();
const rl = useRelocateStore();
const rs = useRestoreStore();

const access = useAccessStore();
const path = computed(() => ws.currentPath ?? "");
const fmtIssue = computed(() => access.issueOf(path.value));
// ---- 问题单号：说明里的号即时高亮并列出 ----
watch(path, (p) => p && void access.loadRules(p), { immediate: true });
const issueRule = computed(() => access.ruleOf(path.value));
let lastMatches: ReturnType<typeof access.matchesOf> = undefined;
const msgMatches = computed(() => {
  const now = access.matchesOf(path.value, message.value);
  if (now) lastMatches = now;
  return now ?? lastMatches ?? [];
});
const hlSegs = computed(() => segments(message.value, msgMatches.value, ""));
const issueLinks = computed(() => {
  const seen = new Set<string>();
  return msgMatches.value.filter((m) => !seen.has(m.id) && !!seen.add(m.id));
});
/** 一个问题单号的样子：手填规则按格式，仓库规则取最近一条带号的说明。 */
const exampleId = computed(() => {
  const r = access.rules[path.value];
  const m = r?.source === "manual" ? r.manual : null;
  if (m) return m.format === "hash" ? "#123" : m.format === "bracket" ? "[123]" : m.format === "prefix" ? `${m.prefix || "ABC"}-123` : "";
  for (const h of history.value.slice(0, 10)) {
    const hit = access.matchesOf(path.value, h.message)?.[0];
    if (hit) return hit.text;
  }
  return "";
});
const hlEl = ref<HTMLElement | null>(null);
function syncHl() {
  if (hlEl.value && area.value) hlEl.value.scrollTop = area.value.scrollTop;
}
const snap = computed(() => wc.snap(path.value));
const phase = computed(() => wc.busy(path.value));
const error = computed(() => wc.errors[path.value] ?? null);
const firstLoad = computed(() => !snap.value && !error.value);
const updating = computed(() => wc.updating !== null && wc.updating.path === path.value);
const checking = computed(() => cs.stage === "checking");
const locked = computed(() => cs.submitting || updating.value || checking.value);
const branch = computed(() => ws.current?.branch ?? "");
const narrow = useNarrow();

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
    if (cat) out.push({ s, cat, ...splitPath(s.path) });
  }
  return out;
});
/** 提交范围（handoff 2.7）：null = 全部改动，否则是分组名；分组没了就当全部。 */
const grp = computed(() => {
  const g = cs.scopeOf(path.value);
  return g && (cl.names.includes(g) || allItems.value.some((i) => i.s.changelist === g)) ? g : null;
});
const items = computed<Item[]>(() => (grp.value ? allItems.value.filter((i) => i.s.changelist === grp.value) : allItems.value));
interface ScopeOpt {
  name: string;
  commitable: number;
  conflicts: number;
}
const scopeOpts = computed<ScopeOpt[]>(() =>
  cl.names.map((name) => {
    const g = allItems.value.filter((i) => i.s.changelist === name);
    return { name, commitable: g.filter((i) => isCommitable(i.cat)).length, conflicts: g.filter((i) => i.cat === "conflict").length };
  }),
);
const allCommitable = computed(() => allItems.value.filter((i) => isCommitable(i.cat)).length);
const scopeMenu = ref(false);
/** 切换范围时要收起的行（路径 → 错开顺序）：先收起 180ms，再换成新范围的列表。 */
const leavingRows = ref<Map<string, number>>(new Map());
let scopeTimer = 0;
function pickScope(name: string | null) {
  scopeMenu.value = false;
  if (name === grp.value) return;
  window.clearTimeout(scopeTimer);
  const keep = new Set(allItems.value.filter((i) => name === null || i.s.changelist === name).map((i) => i.s.path));
  const gone = items.value.filter((i) => !keep.has(i.s.path)).map((i) => i.s.path);
  if (!gone.length || document.documentElement.classList.contains("rm")) {
    leavingRows.value = new Map();
    cs.setScope(path.value, name);
    return;
  }
  leavingRows.value = new Map(gone.map((p, n) => [p, Math.min(n, 10)]));
  scopeTimer = window.setTimeout(() => {
    leavingRows.value = new Map();
    cs.setScope(path.value, name);
  }, 180 + Math.min(gone.length - 1, 10) * 20);
}
const leaveStyle = (paths: string[]) => {
  const orders = paths.map((p) => leavingRows.value.get(p));
  return paths.length && orders.every((o) => o !== undefined) ? { animationDelay: `${Math.min(...(orders as number[])) * 20}ms` } : undefined;
};
const isLeaving = (paths: string[]) => paths.length > 0 && paths.every((p) => leavingRows.value.has(p));
onBeforeUnmount(() => window.clearTimeout(scopeTimer));
const scopeSub = (o: ScopeOpt) => (o.commitable && o.conflicts ? clauses([t("{n} 个可提交", { n: o.commitable }), t("{n} 个有冲突", { n: o.conflicts })]) : o.commitable ? t("{n} 个可提交", { n: o.commitable }) : o.conflicts ? t("{n} 个冲突文件，先解决才能提交", { n: o.conflicts }) : t("分组里没有文件"));
const commitable = computed(() => items.value.filter((i) => isCommitable(i.cat)));
const blocked = computed(() => items.value.filter((i) => !isCommitable(i.cat)).sort((a, b) => ORDER[a.cat] - ORDER[b.cat]));
const ORDER: Record<Cat, number> = { conflict: 0, untracked: 1, missing: 2, modified: 3, added: 4 };

const uncheckedSet = computed(() => new Set(cs.unchecked[path.value] ?? []));
const checked = computed(() => commitable.value.filter((i) => !uncheckedSet.value.has(i.s.path)));
const isChecked = (p: string) => !uncheckedSet.value.has(p);
// ---- 更新时选了「以本地为准」的文件：提交会把服务器上的新改动撤掉，提醒一次，不拦 ----
const upf = useUpfStore();
const keptSet = computed(() => new Set(upf.keptOf(path.value).map((x) => x.replace(/\\/g, "/"))));
watch(() => [path.value, wc.snap(path.value)?.items.length] as const, ([p]) => void upf.loadKept(p), { immediate: true });
const keptShown = computed(() => allItems.value.filter((i) => keptSet.value.has(i.s.path.replace(/\\/g, "/")) && isChecked(i.s.path)));
function setChecked(paths: string[], on: boolean) {
  const cur = new Set(cs.unchecked[path.value] ?? []);
  for (const p of paths) (on ? cur.delete(p) : cur.add(p));
  cs.setUnchecked(path.value, [...cur]);
}

// ---- tree: nested folders, one indent level per depth ----
// Folder chains with a single child folder and nothing else are compacted ("a/b/c").
interface DirRow { kind: "dir"; key: string; label: string; depth: number; paths: string[]; self: Item | null }
interface FileRow { kind: "file"; key: string; depth: number; item: Item; root: boolean }
type Row = DirRow | FileRow;
interface TNode { full: string; dirs: Map<string, TNode>; files: Item[]; self: Item | null }
const newNode = (full: string): TNode => ({ full, dirs: new Map(), files: [], self: null });
const byName = (a: string, b: string) => a.localeCompare(b, "zh-Hans-CN", { numeric: true, sensitivity: "base" });
const isRootPath = (p: string) => p === "" || p === ".";

const tree = computed(() => {
  const root = newNode("");
  const roots: Item[] = [];
  const dirPaths = new Set<string>();
  for (const i of commitable.value) {
    const segs = i.s.path.split("/");
    for (let n = 1; n < segs.length; n++) dirPaths.add(segs.slice(0, n).join("/"));
  }
  for (const i of commitable.value) {
    if (isRootPath(i.s.path)) {
      roots.push(i);
      continue;
    }
    const segs = i.s.path.split("/");
    const isDir = dirPaths.has(i.s.path);
    const dirSegs = isDir ? segs : segs.slice(0, -1);
    let node = root;
    for (let n = 0; n < dirSegs.length; n++) {
      const full = dirSegs.slice(0, n + 1).join("/");
      let next = node.dirs.get(dirSegs[n]);
      if (!next) node.dirs.set(dirSegs[n], (next = newNode(full)));
      node = next;
    }
    if (isDir) node.self = i;
    else node.files.push(i);
  }
  return { root, roots };
});

function pathsUnder(node: TNode): string[] {
  const out = node.self ? [node.self.s.path] : [];
  for (const f of node.files) out.push(f.s.path);
  for (const d of node.dirs.values()) out.push(...pathsUnder(d));
  return out;
}

const rows = computed<Row[]>(() => {
  const out: Row[] = [];
  for (const item of tree.value.roots) out.push({ kind: "file", key: item.s.path || ".", depth: 0, item, root: true });
  const walk = (node: TNode, depth: number) => {
    for (const name of [...node.dirs.keys()].sort(byName)) {
      let d = node.dirs.get(name)!;
      let label = name;
      while (!d.self && d.files.length === 0 && d.dirs.size === 1) {
        const [childName, child] = [...d.dirs.entries()][0];
        label += "/" + childName;
        d = child;
      }
      out.push({ kind: "dir", key: d.full, label, depth, paths: pathsUnder(d), self: d.self });
      if (!shut.value.has(d.full)) walk(d, depth + 1);
    }
    for (const item of [...node.files].sort((a, b) => byName(a.name, b.name))) {
      out.push({ kind: "file", key: item.s.path, depth, item, root: false });
    }
  };
  walk(tree.value.root, 0);
  return out;
});

const shut = ref<Set<string>>(new Set());
function toggleShut(k: string) {
  const s = new Set(shut.value);
  if (s.has(k)) s.delete(k);
  else s.add(k);
  shut.value = s;
}
function dirState(r: DirRow): "on" | "half" | "off" {
  const n = r.paths.filter((p) => isChecked(p)).length;
  return n === 0 ? "off" : n === r.paths.length ? "on" : "half";
}

// ---- focus (diff preview) ----
const focusItem = computed(() => commitable.value.find((i) => i.s.path === cs.focus) ?? null);
watch(
  commitable,
  (list) => {
    if (!list.some((i) => i.s.path === cs.focus)) cs.focus = list[0]?.s.path ?? null;
  },
  { immediate: true },
);
const curDiff = ref<DiffFile | null>(null);
const stamp = ref(0);
watch(snap, (s) => {
  if (s?.touched && !(cs.focus && s.touched.includes(cs.focus))) return;
  stamp.value++;
});
const focusStat = computed(() => (focusItem.value ? snap.value?.stats[focusItem.value.s.path] ?? null : null));

// ---- message ----
const message = computed({
  get: () => cs.draft(path.value),
  set: (v: string) => cs.setDraft(path.value, v),
});
const area = ref<HTMLTextAreaElement | null>(null);
/** 合并留下的记录：说明预填、合并信息提示、被服务器拒绝的红条。 */
const mrec = computed(() => mg.recordOf(path.value));
const rej = computed(() => mg.rejectionOf(path.value));
watch(
  () => [path.value, mrec.value?.message] as const,
  ([p, m]) => {
    if (p && m && !cs.draft(p).trim()) cs.setDraft(p, m);
  },
  { immediate: true },
);
// ---- 按分组（svn changelist）：分组搬到提交页，工作区不再管理 ----
const viewOptions = computed(() => [
  { value: "status" as const, label: t("按目录") },
  { value: "group" as const, label: t("按分组") + (cl.names.length ? ` ${cl.names.length}` : "") },
]);
const inGroups = computed(() => cl.view === "group");
const scrollEl = ref<HTMLElement | null>(null);
const groupBoxes = computed(() =>
  cl.names.map((name) => {
    const list = allItems.value.filter((i) => i.s.changelist === name);
    return { name, items: list, commitable: list.filter((i) => isCommitable(i.cat)), blocked: list.filter((i) => !isCommitable(i.cat)) };
  }),
);
const ungrouped = computed(() => allItems.value.filter((i) => !i.s.changelist && isCommitable(i.cat)));
const blockedShown = computed(() => (inGroups.value ? blocked.value.filter((b) => !b.s.changelist) : blocked.value));
const stateOf = (list: { s: SvnStatus }[]): "on" | "half" | "off" => {
  const n = list.filter((i) => isChecked(i.s.path)).length;
  return n === 0 ? "off" : n === list.length ? "on" : "half";
};
function setView(v: "status" | "group") {
  if (cl.view === v || locked.value) return;
  cl.cancelEdit();
  cl.view = v;
}
function groupMenu(e: MouseEvent, name: string) {
  openContextMenuAt(e.currentTarget as HTMLElement, () => [
    { label: t("改名"), run: () => cl.startRename(name) },
    { label: t("解散分组"), sub: t("文件回到不在分组里，改动不受影响"), run: () => void cl.deleteGroup(name) },
  ]);
}
// 右键文件：移到分组…（和拖拽一致，只作用于右键的这一个文件）
const picker = ref<{ ids: string[]; x: number; y: number } | null>(null);
function fileMenu(e: MouseEvent, file: string) {
  if (locked.value) return;
  const ids = [file];
  const { clientX: x, clientY: y } = e;
  openContextMenu(e, () => {
    const items: ContextMenuItem[] = [{ label: t("移到分组…"), icon: Layers, run: () => void (picker.value = { ids, x, y }) }];
    if (ids.some((id) => cl.groupOf(id))) items.push({ label: t("移出分组"), icon: Undo2, run: () => void cl.moveTo(null, ids) });
    return [...items, ...openEntries(file, true)];
  });
}
const openStore = useOpenFileStore();
/** "用默认程序打开": none for folders; disabled, with the reason, for a file that is not on disk. */
function openEntries(file: string, sepBefore = false): ContextMenuItem[] {
  const i = allItems.value.find((x) => x.s.path === file);
  if (!i || i.s.kind === "dir") return [];
  const deleted = i.s.status_code === "deleted";
  const gone = deleted || i.cat === "missing" || i.s.status_code === "missing";
  const run = () => void openStore.open([{ name: i.name, local: absIn(path.value, i.s.path) }]);
  return [{ label: t("用默认程序打开"), icon: ExternalLink, sepBefore, disabled: gone, sub: gone ? (deleted ? t("这个文件已经删除") : t("磁盘上没有它")) : undefined, run }];
}
/** Rows that cannot be committed (conflicts, missing files) have no grouping actions, only this one. */
function blockedMenu(e: MouseEvent, file: string) {
  openContextMenu(e, () => openEntries(file));
}
const { drag, onDown } = useClDrag({
  enabled: () => inGroups.value && !locked.value && !cl.edit,
  scroller: () => scrollEl.value,
  idsFor: (p) => [p],
  onStart: () => undefined,
  onDrop: (target, ids) => void dropped(target, ids),
});
const dragBad = computed(() => !!drag.value && drag.value.ids.every((id) => !!cl.whyNot(id)));
function boxDrop(name: string | null) {
  const d = drag.value;
  if (!d) return { over: false, deny: false };
  return { over: d.over === (name === null ? "un" : `g:${name}`), deny: dragBad.value };
}
async function dropped(target: string, ids: string[]) {
  const ok = ids.filter((id) => !cl.whyNot(id));
  if (target === "new") {
    cl.startNew(ok, ids.length - ok.length);
    return;
  }
  const name = target === "un" ? null : target.slice(2);
  await cl.moveTo(name, name === null ? ids.filter((id) => cl.groupOf(id)) : ids);
}
function onEditKey(e: KeyboardEvent) {
  if (e.key === "Enter") {
    e.preventDefault();
    void cl.commitEdit();
  } else if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    cl.cancelEdit();
  }
}
const vFocusOnMount = { mounted: (el: HTMLElement) => { (el as HTMLInputElement).focus(); (el as HTMLInputElement).select(); } };

// ---- 撤销 / 恢复的结果条、自动填好的说明 ----
const revRec = computed(() => (mrec.value?.kind === "revert" ? mrec.value : null));
const restoredHere = computed(() => rs.notesOf(path.value).filter((n) => allItems.value.some((i) => i.s.path === n.file)));
const hl = ref(false);
let hlTimer = 0;
watch(
  () => revRec.value?.at,
  (at, old) => {
    if (!at || at === old) return;
    hl.value = true;
    window.clearTimeout(hlTimer);
    hlTimer = window.setTimeout(() => (hl.value = false), 1300);
  },
  { immediate: true },
);
onBeforeUnmount(() => window.clearTimeout(hlTimer));
const autoFilled = computed(() => !!revRec.value && message.value === revRec.value.message);

const canSubmit = computed(() => checked.value.length > 0 && message.value.trim().length > 0 && !locked.value && phase.value !== "loading");

/** "修改 4，新增 2" for the files that will be committed. */
const counts = computed(() => {
  let mod = 0;
  let add = 0;
  let del = 0;
  for (const i of checked.value) {
    if (i.cat === "added") add++;
    else if (i.s.status_code === "deleted") del++;
    else mod++;
  }
  return clauses([mod ? t("修改 {n}", { n: mod }) : "", add ? t("新增 {n}", { n: add }) : "", del ? t("删除 {n}", { n: del, ctx: "count" }) : ""].filter(Boolean));
});
const scope = computed(() => {
  const parts = [counts.value];
  if (branch.value) parts.push(t("提交到 {branch}", { branch: branch.value }));
  if (grp.value) parts.push(t("只提交分组「{group}」", { group: grp.value }));
  const text = clauses(parts.filter(Boolean));
  if (!conflictCount.value) return text;
  const n = conflictCount.value;
  return grp.value ? t("{text}；分组里 {n} 个冲突文件须先解决", { text, n }) : t("{text}；{n} 个冲突文件须先解决后才能提交", { text, n });
});

async function submit() {
  if (!canSubmit.value) return;
  const files = checked.value.map((i) => i.s.path);
  cs.submitting = true;
  cs.progress = null;
  cs.error = null;
  const wcMeta = ws.current;
  const xid = tf.begin({
    op: "commit",
    wcPath: path.value,
    wcName: wcMeta?.name ?? "",
    branch: branch.value.split("/").pop() ?? "",
    subtitle: message.value.trim().split("\n")[0] ?? "",
    podId: POD_TASK,
    retry: () => void submit(),
  });
  xfFilter.value = "all";
  xfFollow.value = true;
  const branchName = branch.value;
  const taskId = pod.task({
    id: POD_TASK,
    title: () => t("正在提交 {n} 个文件", { n: files.length }),
    sub: branchName ? () => t("正在向 {branch} 传输变更数据", { branch: branchName }) : () => t("正在连接服务器"),
    sideText: () => t("正在提交…"),
  });
  try {
    const g = grp.value;
    const res = await runWithAuth((c) => svnCommit(path.value, [...files], message.value.replace(/\s+$/, ""), c, g));
    cs.postCommit[xid] = { server_message: res.server_message, post_commit_warning: res.post_commit_warning };
    tf.finish(xid, { revision: res.revision });
    const left = res.changelist_remaining ?? 0;
    const merged = mg.commitDone(path.value);
    rs.clearNotes(path.value);
    pod.clear("commit-rejected");
    pod.result({
      id: "commit-done",
      tone: "ok",
      title: () => t("已提交 r{rev}", { rev: res.revision }),
      sub: () => (merged ? (merged.kind === "revert" ? t("撤销了 {revs}", { revs: listText(merged.revs.map((r) => `r${r}`)) }) : t("合并了 {name} 的 {n} 个版本", { name: merged.sourceName, n: merged.count })) : g ? (left ? t("{n} 个文件，分组「{group}」还剩 {left} 个文件", { n: files.length, group: g, left }) : t("{n} 个文件，分组「{group}」已清空", { n: files.length, group: g })) : t("{n} 个文件", { n: files.length })),
      buttons: [{ label: () => t("查看历史"), kind: "link", run: () => void router.push("/history") }, { label: () => t("详情"), kind: "link", run: () => tf.openPanel(xid) }],
      ...postCommitPod(res, () => t("已提交 r{rev}", { rev: res.revision }), [{ label: () => t("查看历史"), kind: "link", run: () => void router.push("/history") }]),
    });
    cs.resetCheck();
    cs.setDraft(path.value, "");
    cs.setUnchecked(path.value, []);
    cs.historyOpen = false;
    await wc.refresh(path.value);
    await cl.load(path.value);
    if (g && !left) cs.setScope(path.value, null);
  } catch (e) {
    const err = toCommandError(e);
    // Stopped by the user: nothing was written. Rejections, login problems and the errors the page shows in its own banner are told elsewhere; the rest gets the pod's failure form.
    if (err.kind === "cancelled") tf.stopped(xid);
    else tf.fail(xid, err.message.split("\n")[0], ["authz_denied", "hook_rejected", "auth_required", "cert_untrusted", "out_of_date", "locked", "conflict", "not_working_copy"].includes(err.kind));
    if (err.kind === "authz_denied" || err.kind === "hook_rejected") {
      await mg.reject(path.value, err);
      pod.result({
        id: "commit-rejected",
        tone: "err",
        persistent: true,
        title: () => t("提交被服务器拒绝了"),
        sub: err.kind === "authz_denied" ? () => t("没有这个目录的写权限") : err.hook_fault ? () => t("服务器上的 {hook} 脚本坏了，不是你的提交有问题", { hook: err.hook_fault?.script ?? "" }) : () => t("服务器的提交检查没有通过"),
        buttons: [{ label: () => t("查看原因"), kind: "link", run: () => (mg.rejDlg.open = true) }],
      });
    } else if (err.kind !== "auth_required" && err.kind !== "cert_untrusted" && err.kind !== "cancelled") cs.error = err;
  } finally {
    cs.submitting = false;
    cs.progress = null;
    pod.clear(taskId);
  }
}

// ---- pre-commit check: local rules run before the real commit ----
let checkSeq = 0;
let triggerEl: HTMLElement | null = null;
const addedPaths = computed(() => checked.value.filter((i) => i.cat === "added").map((i) => i.s.path));
const checkedPaths = computed(() => new Set(checked.value.map((i) => i.s.path)));
const commitablePaths = computed(() => new Set(commitable.value.map((i) => i.s.path)));
/** Reminders still open: not handled in the review layer, and still about files that will be committed. */
const remaining = computed<PcFinding[]>(() =>
  cs.findings.filter((f) => !cs.removed.includes(f.id) && (f.kind === "unadded" ? !commitablePaths.value.has(f.file) : checkedPaths.value.has(f.file))),
);
const working = ref<number[]>([]);

/** Click "提交", Cmd/Ctrl+Enter: scan first; a clean result goes straight on to the commit. */
async function requestSubmit() {
  if (!canSubmit.value || cs.stage !== "idle") return;
  // bugtraq:warnifnoissue: 说明里没有问题单号时，提交前确认一次。
  if (issueRule.value?.warn_if_no_issue && access.matchesOf(path.value, message.value) !== undefined && msgMatches.value.length === 0) {
    if (!(await access.askNoIssue())) {
      area.value?.focus();
      return;
    }
  }
  void startCheck(false);
}
async function startCheck(recheckOnly: boolean) {
  const files = checked.value.map((i) => i.s.path);
  if (cs.stage !== "idle" || cs.submitting || files.length === 0) return;
  triggerEl ??= document.activeElement instanceof HTMLElement ? document.activeElement : null;
  cs.locate = null;
  cs.clearReport();
  cs.recheckOnly = recheckOnly;
  cs.stage = "checking";
  const seq = ++checkSeq;
  try {
    const report = await svnPrecommitCheck(path.value, files);
    if (seq !== checkSeq) return;
    if (report.findings.length === 0) {
      cs.stage = "idle";
      if (!recheckOnly) await submit();
      return;
    }
    cs.setReport(report.findings);
    cs.stage = "review";
  } catch (e) {
    if (seq !== checkSeq) return;
    const err = toCommandError(e);
    if (err.kind === "cancelled") {
      cs.stage = "idle";
      return;
    }
    cs.checkError = err;
    cs.stage = "failed";
  }
}
function cancelCheck() {
  if (cs.stage !== "checking") return;
  checkSeq++;
  cs.stage = "idle";
  void svnCancel("precommit").catch(() => undefined);
}

function closeReview() {
  cs.stage = "idle";
}
/** Reminders handled in the layer vanish one by one; when the last one is gone the layer closes. */
watch(
  () => [remaining.value.length, cs.stage] as const,
  ([n, stage]) => {
    if (stage === "review" && n === 0) cs.stage = "idle";
  },
);
function uncheckFinding(f: PcFinding) {
  setChecked([f.file], false);
  cs.removed.push(f.id);
}
async function addFinding(f: PcFinding) {
  if (working.value.includes(f.id)) return;
  working.value.push(f.id);
  try {
    await svnAdd(path.value, [f.file]);
    setChecked([f.file], true);
    cs.removed.push(f.id);
    await wc.refresh(path.value);
  } catch (e) {
    toast.error(toCommandError(e).message);
  } finally {
    working.value = working.value.filter((x) => x !== f.id);
  }
}
/** "仍要提交": a confirmation first, unless only forgotten files are left (nothing risky is written). */
function forceSubmit() {
  if (checked.value.length === 0) return;
  if (remaining.value.every((f) => f.kind === "unadded")) {
    cs.stage = "idle";
    void submit();
  } else cs.stage = "confirm";
}
function confirmSubmit() {
  cs.stage = "idle";
  void submit();
}
function retryCheck() {
  cs.stage = "idle";
  void startCheck(cs.recheckOnly);
}
function skipCheck() {
  cs.stage = "idle";
  void submit();
}

/** "查看位置": close the layer, show the file in the tree and the diff, and mark the line. */
function locateFinding(f: PcFinding) {
  if (f.line == null || (f.kind !== "secret" && f.kind !== "debug")) return;
  const card = document.querySelector<HTMLElement>(".pk-dlg");
  const from = card ? { rect: card.getBoundingClientRect(), bg: getComputedStyle(card).backgroundColor } : null;
  cs.locate = { file: f.file, line: f.line, kind: f.kind, rule: f.rule };
  cs.focus = f.file;
  cs.stage = "idle";
  if (from) void morphIntoPod(from.rect, from.bg);
  const open = new Set(shut.value);
  for (const k of shut.value) if (f.file.startsWith(k + "/")) open.delete(k);
  shut.value = open;
  void nextTick(() => document.querySelector(".cm-tree .cm-tr.sel")?.scrollIntoView({ block: "nearest" }));
}
/** 审阅层收进状态舱：共享元素，位置 / 尺寸 / 圆角 / 底色一起变（300ms 弹簧），随后 120ms 淡出；减弱动态效果时不做。 */
async function morphIntoPod(rect: DOMRect, bg: string) {
  if (document.documentElement.classList.contains("rm")) return;
  await nextTick();
  await new Promise((r) => requestAnimationFrame(r));
  const podEl = document.querySelector<HTMLElement>(".pod");
  if (!podEl) return;
  const to = podEl.getBoundingClientRect();
  const g = document.createElement("div");
  g.setAttribute("aria-hidden", "true");
  g.style.cssText = `position:fixed;z-index:70;pointer-events:none;left:${rect.left}px;top:${rect.top}px;width:${rect.width}px;height:${rect.height}px;border-radius:24px;background:${bg};backdrop-filter:blur(24px) saturate(1.7);-webkit-backdrop-filter:blur(24px) saturate(1.7)`;
  document.body.appendChild(g);
  podEl.style.opacity = "0";
  const spring = getComputedStyle(document.documentElement).getPropertyValue("--spring").trim() || "ease-out";
  const done = () => {
    podEl.style.opacity = "";
    g.remove();
  };
  try {
    await g.animate(
      [{}, { left: `${to.left}px`, top: `${to.top}px`, width: `${to.width}px`, height: `${to.height}px`, borderRadius: "22px", backgroundColor: getComputedStyle(podEl).backgroundColor }],
      { duration: 300, easing: spring, fill: "forwards" },
    ).finished;
    podEl.style.opacity = "";
    await g.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 120, easing: "cubic-bezier(.2,0,0,1)" }).finished;
  } catch {
    /* animation cancelled */
  }
  done();
}
const locateProp = computed<DiffLocate | null>(() => {
  const l = cs.locate;
  if (!l || !focusItem.value || l.file !== focusItem.value.s.path) return null;
  const text = l.kind === "secret" ? t("疑似密钥：新增行疑似包含写死的密钥或凭证") : t("调试代码：新增行包含 {rule}", { rule: l.rule ?? t("调试输出") });
  return { line: l.line, kind: l.kind, text };
});

function toggleGroup(key: string) {
  cs.groupOpen[key] = !cs.groupOpen[key];
}

/** Focus goes back to where the check was started (or the commit button) once the flow is over. */
watch(
  () => cs.stage,
  async (stage) => {
    if (stage !== "idle") return;
    const el = triggerEl;
    triggerEl = null;
    if (cs.submitting || cs.locate) return;
    await nextTick();
    const target = el?.isConnected && !(el as HTMLButtonElement).disabled ? el : document.querySelector<HTMLElement>(".cm-submit");
    target?.focus();
  },
);

// ---- transfer in place: the list and the card come from the transfer store ----
const xs = computed(() => {
  void tf.tick;
  const x = tf.latestOf(path.value);
  return x && x.op === "commit" && !x.dismissed ? x : null;
});
const xfFilter = ref<"all" | "rest" | "bad">("all");
const xfFollow = ref(true);
const xfCounts = computed(() => (xs.value ? tf.counts(xs.value) : { all: 0, done: 0, conf: 0, fail: 0, rest: 0, bad: 0 }));
/** "写下一条": the finished transfer goes away, the message area is free again. */
function againCommit() {
  const cancelled = xs.value?.phase === "cancelled";
  if (xs.value) tf.dismiss(xs.value.id);
  if (cancelled) void requestSubmit();
  else void nextTick(() => area.value?.focus());
}
function nextCommit() {
  if (xs.value) tf.dismiss(xs.value.id);
  void nextTick(() => area.value?.focus());
}
const XF_SEG = [
  { value: "all", get label() { return t("全部"); } },
  { value: "rest", get label() { return t("剩余"); } },
  { value: "bad", get label() { return t("有问题"); } },
];

async function updateThenCommit() {
  const res = await wc.runUpdate(path.value);
  if (!res) return;
  cs.error = null;
  if (res.conflicts.length) void router.push("/workspace");
  else toast.success(() => t("已更新到 r{rev}", { rev: res.revision }));
}

async function cleanupThenRefresh() {
  if (await wc.cleanup(path.value)) await wc.refresh(path.value);
}

async function addFile(p: string) {
  try {
    await svnAdd(path.value, [p]);
  } catch (e) {
    toast.error(toCommandError(e).message);
  }
  await wc.refresh(path.value);
}

// ---- message history popover ----
const history = ref<MessageEntry[]>([]);
async function toggleHistory() {
  if (cs.historyOpen) {
    cs.historyOpen = false;
    return;
  }
  try {
    history.value = (await svnMessageHistory()).slice(0, 5);
  } catch {
    history.value = [];
  }
  cs.historyOpen = true;
}
function fillFrom(text: string) {
  message.value = text;
  cs.historyOpen = false;
  void nextTick(() => area.value?.focus());
}
function onDocDown(e: MouseEvent) {
  if (scopeMenu.value && !(e.target as HTMLElement).closest(".cm-scope-w")) scopeMenu.value = false;
  if (cs.historyOpen && !(e.target as HTMLElement).closest(".cm-hist")) cs.historyOpen = false;
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape" && cs.stage === "checking") {
    e.stopPropagation();
    cancelCheck();
    return;
  }
  if (e.key === "Escape" && cs.historyOpen) {
    e.stopPropagation();
    cs.historyOpen = false;
  }
}

function onFocus() {
  if (settings.autoRefresh) return;
  if (path.value && !locked.value && phase.value === "idle") void wc.refresh(path.value, { quiet: true });
}
onMounted(() => {
  document.addEventListener("mousedown", onDocDown, true);
  document.addEventListener("keydown", onKey, true);
  window.addEventListener("focus", onFocus);
});
onBeforeUnmount(() => {
  document.removeEventListener("mousedown", onDocDown, true);
  document.removeEventListener("keydown", onKey, true);
  window.removeEventListener("focus", onFocus);
  cs.historyOpen = false;
  if (cs.stage === "checking") void svnCancel("precommit").catch(() => undefined);
  checkSeq++;
  cs.resetCheck();
});
watch(
  path,
  (p, old) => {
    if (p) void wc.refresh(p);
    cs.error = null;
    if (old !== undefined && p !== old) {
      if (cs.stage === "checking") void svnCancel("precommit").catch(() => undefined);
      checkSeq++;
      cs.resetCheck();
    }
  },
  { immediate: true },
);
// Focus the message box once the files are there (unless a draft is being kept or the page is busy).
watch(
  () => !!snap.value && commitable.value.length > 0,
  async (ready) => {
    if (!ready) return;
    await nextTick();
    if (!locked.value && !cs.historyOpen) area.value?.focus();
  },
  { immediate: true },
);

const subText = computed(() => (branch.value ? t("到 {branch}", { branch: branch.value }) : ""));
const conflictCount = computed(() => blocked.value.filter((b) => b.cat === "conflict").length);
watch(
  () => blocked.value.filter((b) => b.cat === "conflict").map((b) => b.s.path),
  (list) => {
    if (path.value && list.length) cf.prefetch(path.value, list);
  },
  { immediate: true },
);
/** "文本冲突" / "属性冲突" / "树冲突" / "二进制冲突" for a blocked conflict row. */
function conflictReason(s: SvnStatus): string {
  const kind = cf.get(path.value, s.path)?.detail?.kind ?? s.conflict_kind ?? "text";
  return kind === "tree" ? t("树冲突") : kind === "property" ? t("属性冲突") : kind === "binary" ? t("二进制冲突") : t("文本冲突");
}
function goResolve(file: string) {
  wsView.selected = [file];
  wsView.focus = file;
  wsView.anchor = file;
  void router.push({ name: "conflict", query: { file } });
}
const reasonOf = (cat: Cat) => (cat === "untracked" ? [t("未加入版本控制"), t("未加入")] : [t("文件已缺失"), t("已缺失")]);

// ---- tree helpers ----
const BADGE = { conflict: "C", prop: "C", modified: "M", added: "A", untracked: "U", missing: "X", deleted: "D" } as const;
const BADGE_CH = { conflict: "C", prop: "C", modified: "M", added: "A", untracked: "?", missing: "!", deleted: "D" } as const;
const BADGE_LABEL = { get conflict() { return t("冲突"); }, get prop() { return t("属性冲突"); }, get modified() { return t("已修改"); }, get added() { return t("新增"); }, get untracked() { return t("未跟踪"); }, get missing() { return t("缺失"); }, get deleted() { return t("删除"); } } as const;
const bk = (s: SvnStatus) => badgeKind(s);
const isPropOnly = (s: SvnStatus) => s.status_code === "normal" && s.prop_status !== "none";
const allState = computed<"on" | "half" | "off">(() => {
  const n = checked.value.length;
  return n === 0 ? "off" : n === commitable.value.length ? "on" : "half";
});
const dirLabel = (d: string) => (d ? `\u200E${d}\u200E` : t("工作副本根目录"));
const charCount = computed(() => Array.from(message.value).length);
const draftKept = computed(() => !checking.value && !cs.submitting && !!cs.error && !!message.value);
const msgHint = computed(() => (checking.value ? t("检查期间已锁定") : cs.submitting ? t("提交期间已锁定") : draftKept.value ? t("已保留草稿") : ""));
const onlyConflicts = computed(() => !!grp.value && commitable.value.length === 0 && blocked.value.length > 0);
const emptyDesc = computed(() => (blocked.value.length ? t("剩下的冲突、未跟踪和缺失文件要先处理。") : t("当前工作副本没有待提交的改动。")));

// ---- 提交前检查四项的状态（右栏）----
type RuleKind = "secret" | "debug" | "large" | "unadded";
const RULES: { kind: RuleKind; label: string; icon: typeof KeyRound }[] = [
  { kind: "secret", get label() { return t("疑似密钥"); }, icon: KeyRound },
  { kind: "debug", get label() { return t("调试代码"); }, icon: Bug },
  { kind: "large", get label() { return t("大文件"); }, icon: FileWarning },
  { kind: "unadded", get label() { return t("可能漏加"); }, icon: FilePlus },
];
const ruleRows = computed(() =>
  RULES.map((r) => {
    if (checking.value) return { ...r, cls: "run", text: t("检查中") };
    if (cs.findings.length === 0) return { ...r, cls: "", text: "" };
    const n = remaining.value.filter((f) => f.kind === r.kind).length;
    if (n === 0) return { ...r, cls: "pass", text: t("没有发现") };
    return { ...r, cls: r.kind === "secret" ? "red" : "hit", text: r.kind === "large" || r.kind === "unadded" ? t("{n} 个", { n, ctx: "hit" }) : t("{n} 处", { n, ctx: "hit" }) };
  }),
);
const rulesHint = computed(() => (cs.findings.length === 0 && !checking.value ? t("点提交时在本机检查") : ""));

// ---- 状态舱：检查中、查看位置、提交失败（handoff 3.2）----
const POD_CHECK = "commit-check";
const POD_LOCATE = "commit-locate";
const POD_TASK = "commit-task";
const POD_ERR = "commit-err";
watch(
  () => [checking.value, checked.value.length, narrow.value] as const,
  ([on, n, small]) => {
    if (!on) {
      pod.clear(POD_CHECK);
      return;
    }
    pod.check({
      id: POD_CHECK,
      tone: "scan",
      title: () => t("正在本机检查 {n} 个文件", { n }),
      sub: small ? () => t("检查新增改动、大文件与同目录未加入文件") : () => t("检查新增改动中的调试代码、疑似密钥、大文件与同目录未加入文件"),
      progress: null,
      buttons: [{ label: () => t("取消"), kind: "secondary", run: cancelCheck }],
    });
  },
  { immediate: true },
);
watch(
  () => [cs.locate, remaining.value.length, cs.stage, narrow.value, locked.value, checked.value.length] as const,
  ([loc, left, stage, small, lock, n]) => {
    if (!loc || left === 0 || stage !== "idle") {
      pod.clear(POD_LOCATE);
      return;
    }
    const name = splitPath(loc.file).name;
    pod.check({
      id: POD_LOCATE,
      tone: "warn",
      title: small ? () => t("还有 {n} 处提醒", { n: left }) : () => t("提交前检查还有 {n} 处提醒", { n: left }),
      line2: small ? () => t("{name} 第 {line} 行", { name, line: loc.line ?? "" }) : () => t("当前定位：{name} 第 {line} 行", { name, line: loc.line ?? "" }),
      closable: true,
      onClose: () => {
        cs.locate = null;
      },
      buttons: [
        { label: () => t("重新检查"), kind: "secondary", icon: RefreshCw, disabled: lock || n === 0, run: () => void startCheck(true) },
        { label: () => t("查看全部提醒"), kind: "primary", run: () => (cs.stage = "review") },
      ],
    });
  },
  { immediate: true },
);
watch(
  () => cs.error,
  (err) => {
    if (!err) {
      pod.clear(POD_ERR);
      return;
    }
    const ood = err.kind === "out_of_date";
    pod.result({
      id: POD_ERR,
      tone: "err",
      title: ood ? () => t("提交失败，文件版本过旧") : () => t("提交失败"),
      sub: () => t("提交说明和勾选都保留着"),
      buttons: ood ? [{ label: () => t("更新"), kind: "primary", icon: ArrowDownToLine, run: () => void updateThenCommit() }] : [],
    });
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  pod.clear(POD_CHECK);
  pod.clear(POD_LOCATE);
  pod.clear(POD_ERR);
});
</script>

<template>
  <header class="cm-bar">
    <h1>{{ t("提交") }}</h1>
    <span v-if="!fmtIssue" class="cm-scope-w">
      <Btn :class="['cm-scope', { grp }]" variant="glass" :on="!!grp" :disabled="locked" :title="t('一次只提交一部分')" aria-haspopup="menu" :aria-expanded="scopeMenu" @click="scopeMenu = !scopeMenu">
        <Layers class="ic sm" /><span class="gn">{{ grp ?? t('全部改动') }}</span><ChevronDown class="ic sm" />
      </Btn>
      <Transition name="pop">
        <div v-if="scopeMenu" class="menu-pop" role="menu" :aria-label="t('提交范围')">
          <div class="m-h">{{ t("一次只提交一部分") }}</div>
          <button type="button" class="side-menu-item" role="menuitemradio" :aria-checked="!grp" @click="pickScope(null)">
            <Layers class="ic" /><span class="m-t">{{ t("全部改动") }}<span class="m-s">{{ t("{n} 个可提交", { n: allCommitable }) }}</span></span><Check v-if="!grp" class="ic menu-check" />
          </button>
          <template v-if="scopeOpts.length">
            <div class="m-sep" />
            <div class="m-h">{{ t("改动分组") }}</div>
            <button v-for="o in scopeOpts" :key="o.name" type="button" class="side-menu-item" role="menuitemradio" :aria-checked="grp === o.name" :disabled="!o.commitable && !o.conflicts" @click="pickScope(o.name)">
              <Layers class="ic" /><span class="m-t">{{ o.name }}<span class="m-s">{{ scopeSub(o) }}</span></span><Check v-if="grp === o.name" class="ic menu-check" />
            </button>
          </template>
        </div>
      </Transition>
    </span>
    <span v-if="subText && !narrow" class="cm-sub trunc">{{ subText }}</span>
    <span class="cm-sp" />
    <span class="cm-hist">
      <Btn v-if="!fmtIssue" class="hist-btn" variant="glass" :on="cs.historyOpen" :disabled="locked" :title="narrow ? t('历史说明') : undefined" aria-haspopup="listbox" :aria-expanded="cs.historyOpen" @click="toggleHistory">
        <History class="ic sm" />{{ narrow ? "" : t('历史说明') }}
      </Btn>
      <Transition name="pop">
        <div v-if="cs.historyOpen" class="menu-pop" role="listbox">
          <div class="cm-hist-h"><span>{{ t("最近提交说明") }}</span><span>{{ t("点击填入") }}</span></div>
          <div v-if="history.length === 0" class="cm-hist-empty">{{ t("暂无历史提交说明") }}</div>
          <button v-for="(h, i) in history" :key="i" type="button" class="side-menu-item" role="option" @click="fillFrom(h.message)">
            <span class="m-col"><span class="m-t">{{ h.message }}</span><span v-if="h.revision || h.date" class="m-when mono">{{ [h.revision ? `r${h.revision}` : "", relativeDateTime(h.date)].filter(Boolean).join(WIDE_SPACE) }}</span></span>
          </button>
        </div>
      </Transition>
    </span>
  </header>

  <div class="cm-canvas">
    <WcFormatCard v-if="fmtIssue" :path="path" :narrow="narrow" />
    <!-- 读取状态失败 -->
    <section v-else-if="error" class="paper cm-full">
      <ErrorState :title="t('读取工作副本状态失败')" :detail="error.message">
        <Btn v-if="error.kind === 'locked'" variant="primary" @click="cleanupThenRefresh">{{ t("清理（cleanup）") }}</Btn>
        <Btn :variant="error.kind === 'locked' ? 'default' : 'primary'" @click="wc.refresh(path)"><RefreshCw class="ic sm" />{{ t("重试") }}</Btn>
      </ErrorState>
    </section>

    <!-- 没有可提交的文件 -->
    <section v-else-if="!firstLoad && commitable.length === 0 && !xs" class="paper cm-full">
      <EmptyState :title="onlyConflicts ? t('分组「{group}」里没有可提交的文件', { group: grp ?? '' }) : t('没有可提交的文件')" :desc="onlyConflicts ? t('这组剩下的冲突文件要先解决。') : emptyDesc" :tone="blocked.length ? undefined : 'ok'">
        <template #icon><Upload v-if="blocked.length" /><CircleCheck v-else /></template>
        <template v-if="snap?.revision != null" #meta><span class="tag neu mono">{{ t("当前版本 r{rev}", { rev: snap.revision }) }}</span></template>
        <Btn v-if="onlyConflicts" variant="primary" @click="pickScope(null)">{{ t("提交全部改动") }}</Btn>
        <Btn v-if="blocked.length" @click="router.push('/workspace')">{{ t("回到工作区") }}</Btn>
      </EmptyState>
    </section>

    <template v-else>
      <!-- 左：要提交的文件 -->
      <section :class="['paper', 'cm-tree', { 'cm-lock': locked && !xs }]">
        <!-- 提交中和提交后：左侧列表就是传输清单 -->
        <template v-if="xs">
          <div class="cm-sech xf-sech">
            <span>{{ xs.phase === "done" ? t('已提交') : t('正在提交') }}</span><span class="ct">{{ xfCounts.done }} / {{ xfCounts.all }}</span>
            <span class="grow" />
            <Seg class="cg-seg" :options="XF_SEG" :model-value="xfFilter" :aria-label="t('清单筛选')" @update:model-value="xfFilter = $event as 'all' | 'rest' | 'bad'; xfFollow = true" />
          </div>
          <div class="xf-cm-list">
            <TransferList :session="xs" :filter="xfFilter" :follow="xfFollow" @update:follow="xfFollow = $event" />
          </div>
        </template>
        <template v-else>
        <div class="cm-sech">
          <template v-if="firstLoad"><Skeleton class="sk-cb" :w="15" :h="15" /><Skeleton :w="96" /></template>
          <template v-else>
            <button type="button" :class="['cb', { on: allState === 'on', half: allState === 'half' }]" role="checkbox" :aria-checked="allState === 'half' ? 'mixed' : allState === 'on'" :aria-label="t('全选可提交项')" @click="setChecked(commitable.map((i) => i.s.path), allState !== 'on')">
              <Check v-if="allState === 'on'" class="ic inv xs" />
            </button>
            {{ t("要提交的文件") }}<span class="ct">{{ checked.length }} / {{ commitable.length }}</span>
            <Seg class="cg-seg" :options="viewOptions" :model-value="cl.view" :aria-label="t('文件列表方式')" @update:model-value="setView" />
          </template>
        </div>
        <div v-if="revRec && !firstLoad" class="ac-strip" role="status"><Undo2 class="ic" /><span><b>{{ t("撤销 {revs} 的结果", { revs: listText(revRec.revs.map((r) => `r${r}`)) }) }}</b></span><button type="button" class="link-btn" @click="mg.askUndo(revRec.snapshotId)">{{ t("退回操作前") }}</button></div>
        <div v-for="n in restoredHere" :key="n.file" class="ac-strip" role="status"><Info class="ic" /><span><T k="{name} 恢复成了 r{rev} 的样子" :params="{ rev: n.rev }"><template #name><b>{{ n.file.split("/").pop() }}</b></template></T></span></div>
        <div v-if="upto.pinnedCur && !firstLoad" class="note warn pin-n" role="status"><Pin class="ic" /><span>{{ t("工作副本停在 r{rev}。改过的文件如果在服务器上更新过，提交会被拒绝；先回到最新再提交更稳妥。", { rev: upto.pinnedCur }) }}<button type="button" class="link-btn" @click="upto.backToLatest()">{{ t("回到最新") }}</button></span></div>
        <div v-if="grp && !firstLoad" class="scope-strip"><Layers class="ic" /><span><T k="只提交分组「{group}」里的文件。提交成功后，svn 会自动把它们移出这个分组。"><template #group><b>{{ grp }}</b></template></T></span></div>
        <div v-if="firstLoad" class="cm-scroll" aria-busy="true">
          <template v-for="g in 2" :key="g">
            <div class="cm-tr dir" style="--d: 0"><Skeleton class="sk-cb" :w="14" :h="14" /><Skeleton class="sk-cb" :w="15" :h="15" /><Skeleton class="sk-cb" :w="15" :h="15" /><Skeleton :w="g === 1 ? 120 : 96" :h="10" /></div>
            <div v-for="w in (g === 1 ? [150, 118, 166] : [132, 158])" :key="w" class="cm-tr file" style="--d: 1"><Skeleton class="sk-cb" :w="15" :h="15" /><Skeleton shape="sq" /><Skeleton :w="w" /></div>
          </template>
        </div>
        <div v-else ref="scrollEl" class="cm-scroll">
          <template v-if="inGroups">
            <div class="cg-hint"><Info class="ic" /><span>{{ t("一次只提交一部分：勾一个分组就只提交这组。把文件拖到别的分组里重新归类。") }}</span></div>
            <div v-if="cl.edit?.gid === 'new'" class="cg-g">
              <div class="cg-edit"><Layers class="ic gi" /><input v-focus-on-mount v-model="cl.edit.value" :placeholder="t('分组名称')" :aria-label="t('分组名称')" maxlength="40" @input="cl.edit && (cl.edit.err = null)" @keydown="onEditKey" /><Btn variant="ghost" size="xs" icon :title="t('确定（Enter）')" @click="cl.commitEdit()"><Check /></Btn><Btn variant="ghost" size="xs" icon :title="t('取消（Esc）')" @click="cl.cancelEdit()"><X /></Btn></div>
              <div v-if="cl.edit.err" class="cg-err" role="alert">{{ cl.edit.err }}</div>
            </div>
            <div v-for="g in groupBoxes" :key="g.name" :class="['cg-g', { over: boxDrop(g.name).over && !boxDrop(g.name).deny, deny: boxDrop(g.name).over && boxDrop(g.name).deny }]" role="group" :aria-label="t('分组 {name}，{n} 个文件', { name: g.name, n: g.items.length })" :data-drop="`g:${g.name}`">
              <div v-if="cl.edit?.gid === g.name" class="cg-edit"><Layers class="ic gi" /><input v-focus-on-mount v-model="cl.edit.value" :aria-label="t('分组名称')" maxlength="40" @input="cl.edit && (cl.edit.err = null)" @keydown="onEditKey" /><Btn variant="ghost" size="xs" icon :title="t('确定（Enter）')" @click="cl.commitEdit()"><Check /></Btn><Btn variant="ghost" size="xs" icon :title="t('取消（Esc）')" @click="cl.cancelEdit()"><X /></Btn></div>
              <div v-else class="cg-h">
                <button v-if="g.commitable.length" type="button" :class="['cb', { on: stateOf(g.commitable) === 'on', half: stateOf(g.commitable) === 'half' }]" role="checkbox" :aria-checked="stateOf(g.commitable) === 'half' ? 'mixed' : stateOf(g.commitable) === 'on'" :aria-label="t('选中分组 {name} 里的文件', { name: g.name })" @click="setChecked(g.commitable.map((i) => i.s.path), stateOf(g.commitable) !== 'on')"><Check v-if="stateOf(g.commitable) === 'on'" class="ic inv xs" /></button>
                <Layers class="ic gi" /><span class="gn">{{ g.name }}</span><span class="ct" :data-ct="g.name">{{ g.items.length }}</span><span class="sp" />
                <button v-if="g.commitable.length" type="button" class="link-btn" @click="pickScope(g.name)">{{ t("只提交这组") }}</button>
                <Btn variant="ghost" size="xs" icon :title="t('分组操作')" aria-haspopup="menu" @click="groupMenu($event, g.name)"><Ellipsis /></Btn>
              </div>
              <div v-if="cl.edit?.gid === g.name && cl.edit.err" class="cg-err" role="alert">{{ cl.edit.err }}</div>
              <div v-for="i in g.commitable" :key="i.s.path" :class="['cm-tr file cg-f', { sel: cs.focus === i.s.path }]" :style="{ '--d': 0 }" :title="i.s.path" @click="cs.focus = i.s.path" @pointerdown="onDown($event, i.s.path)" @contextmenu="fileMenu($event, i.s.path)">
                <span class="gr"><GripVertical class="ic" /></span>
                <button type="button" :class="['cb', { on: isChecked(i.s.path) }]" role="checkbox" :aria-checked="isChecked(i.s.path)" @click.stop="setChecked([i.s.path], !isChecked(i.s.path))"><Check v-if="isChecked(i.s.path)" class="ic inv xs" /></button>
                <span :class="['badge', BADGE[bk(i.s)]]" :aria-label="BADGE_LABEL[bk(i.s)]">{{ BADGE_CH[bk(i.s)] }}</span>
                <span class="nm trunc">{{ i.name }}</span><span class="dir-l trunc">{{ i.dir }}</span>
              </div>
              <div v-for="b in g.blocked" :key="b.s.path" class="cm-tr blocked cfrow cg-f" :title="b.s.path" @contextmenu="blockedMenu($event, b.s.path)">
                <span :class="['badge', BADGE[bk(b.s)]]" :aria-label="BADGE_LABEL[bk(b.s)]">{{ BADGE_CH[bk(b.s)] }}</span>
                <span class="nm trunc">{{ b.name }}</span><span class="why">{{ b.cat === "conflict" ? conflictReason(b.s) : reasonOf(b.cat)[1] }}</span>
                <button v-if="b.cat === 'conflict' && !locked" type="button" class="link-btn" @click.stop="goResolve(b.s.path)">{{ t("去解决") }}</button>
              </div>
              <div v-if="!g.items.length" class="cg-err" style="color: var(--ink-3)">{{ t("把文件拖到这里") }}</div>
            </div>
            <div :class="['cg-g', { over: boxDrop(null).over && !boxDrop(null).deny }]" role="group" :aria-label="t('不在分组里')" data-drop="un">
              <div class="cg-h">
                <button v-if="ungrouped.length" type="button" :class="['cb', { on: stateOf(ungrouped) === 'on', half: stateOf(ungrouped) === 'half' }]" role="checkbox" :aria-checked="stateOf(ungrouped) === 'half' ? 'mixed' : stateOf(ungrouped) === 'on'" :aria-label="t('选中不在分组里的文件')" @click="setChecked(ungrouped.map((i) => i.s.path), stateOf(ungrouped) !== 'on')"><Check v-if="stateOf(ungrouped) === 'on'" class="ic inv xs" /></button>
                <span class="gn">{{ t("不在分组里") }}</span><span class="ct">{{ ungrouped.length }}</span>
              </div>
              <div v-for="i in ungrouped" :key="i.s.path" :class="['cm-tr file cg-f', { sel: cs.focus === i.s.path }]" :style="{ '--d': 0 }" :title="i.s.path" @click="cs.focus = i.s.path" @pointerdown="onDown($event, i.s.path)" @contextmenu="fileMenu($event, i.s.path)">
                <span class="gr"><GripVertical class="ic" /></span>
                <button type="button" :class="['cb', { on: isChecked(i.s.path) }]" role="checkbox" :aria-checked="isChecked(i.s.path)" @click.stop="setChecked([i.s.path], !isChecked(i.s.path))"><Check v-if="isChecked(i.s.path)" class="ic inv xs" /></button>
                <span :class="['badge', BADGE[bk(i.s)]]" :aria-label="BADGE_LABEL[bk(i.s)]">{{ BADGE_CH[bk(i.s)] }}</span>
                <span class="nm trunc">{{ i.name }}</span><span class="dir-l trunc">{{ i.dir }}</span>
              </div>
            </div>
            <div class="cg-new"><Btn variant="out" size="xs" :disabled="locked || !!cl.edit" data-drop="new" @click="cl.startNew()"><LayersPlus class="ic sm" />{{ t("新建分组") }}</Btn></div>
          </template>
          <template v-else v-for="r in rows" :key="r.kind + ':' + r.key">
            <div v-if="r.kind === 'dir'" :class="['cm-tr dir', { leaving: isLeaving(r.paths) }]" :style="{ '--d': r.depth, ...leaveStyle(r.paths) }" :title="r.key" @click="r.self && (cs.focus = r.self.s.path)">
              <button type="button" :class="['chev', { shut: shut.has(r.key) }]" :aria-label="shut.has(r.key) ? t('展开') : t('折叠')" @click.stop="toggleShut(r.key)"><ChevronDown class="ic" /></button>
              <button type="button" :class="['cb', { on: dirState(r) === 'on', half: dirState(r) === 'half' }]" role="checkbox" :aria-checked="dirState(r) === 'half' ? 'mixed' : dirState(r) === 'on'" @click.stop="setChecked(r.paths, dirState(r) !== 'on')">
                <Check v-if="dirState(r) === 'on'" class="ic inv xs" />
              </button>
              <Folder class="fo" /><span class="dn trunc">{{ r.label }}</span>
              <span v-if="r.self" :class="['badge', BADGE[bk(r.self.s)]]" :aria-label="BADGE_LABEL[bk(r.self.s)]">{{ BADGE_CH[bk(r.self.s)] }}</span>
            </div>
            <div v-else :class="['cm-tr file', { sel: cs.focus === r.item.s.path, leaving: isLeaving([r.item.s.path]) }]" :style="{ '--d': r.depth, ...leaveStyle([r.item.s.path]) }" :title="r.root ? t('工作副本根目录') : r.item.s.path" @click="cs.focus = r.item.s.path" @contextmenu="fileMenu($event, r.item.s.path)">
              <button type="button" :class="['cb', { on: isChecked(r.item.s.path) }]" role="checkbox" :aria-checked="isChecked(r.item.s.path)" @click.stop="setChecked([r.item.s.path], !isChecked(r.item.s.path))">
                <Check v-if="isChecked(r.item.s.path)" class="ic inv xs" />
              </button>
              <span :class="['badge', BADGE[bk(r.item.s)]]" :aria-label="BADGE_LABEL[bk(r.item.s)]">{{ BADGE_CH[bk(r.item.s)] }}</span>
              <span class="nm trunc">{{ r.root ? "." : r.item.name }}</span>
              <span v-if="r.root" class="root">{{ t("根目录") }}</span>
              <span v-else-if="isPropOnly(r.item.s)" class="tag neu">{{ t("属性") }}</span>
              <span v-if="keptSet.has(r.item.s.path.replace(/\\/g, '/'))" class="tag upf-tg" :title="t('更新时选了以本地为准：提交会把服务器上的新改动撤掉')">{{ t("以本地为准") }}</span>
            </div>
          </template>
          <template v-if="blockedShown.length">
            <div class="cm-sepl" />
            <div class="cm-sech sub"><span>{{ t("不能提交") }}</span><span class="ct">{{ conflictCount ? t('{total}（其中 {n} 个有冲突）', { total: blockedShown.length, n: conflictCount }) : blockedShown.length }}</span></div>
            <div v-for="b in blockedShown" :key="b.s.path" :class="['cm-tr blocked', { cfrow: b.cat === 'conflict', leaving: isLeaving([b.s.path]) }]" :style="leaveStyle([b.s.path])" :title="b.s.path">
              <span :class="['badge', BADGE[bk(b.s)]]" :aria-label="BADGE_LABEL[bk(b.s)]">{{ BADGE_CH[bk(b.s)] }}</span>
              <span class="nm trunc">{{ b.name }}</span>
              <span class="why" :title="b.cat === 'conflict' ? t('有冲突，解决后才能提交') : reasonOf(b.cat)[0]">{{ b.cat === "conflict" ? conflictReason(b.s) : reasonOf(b.cat)[1] }}</span>
              <button v-if="b.cat === 'conflict' && !locked" type="button" class="link-btn" @click.stop="goResolve(b.s.path)">{{ t("去解决") }}</button>
              <button v-if="b.cat === 'untracked' && !locked" type="button" class="link-btn" @click.stop="addFile(b.s.path)">{{ t("加入") }}</button>
            </div>
          </template>
        </div>
        </template>
      </section>

      <!-- 中：差异 -->
      <section class="paper cm-diff">
        <template v-if="focusItem">
          <div class="cm-dh">
            <span :class="['badge', BADGE[bk(focusItem.s)]]" :aria-label="BADGE_LABEL[bk(focusItem.s)]">{{ BADGE_CH[bk(focusItem.s)] }}</span>
            <div class="cm-dt">
              <div class="fn trunc">{{ focusItem.name }}</div>
              <div class="fp trunc" :title="focusItem.s.path">{{ dirLabel(focusItem.dir) }}</div>
            </div>
            <FileStat :stat="focusStat" />
            <DiffTools :ext="focusItem.cat === 'modified' && curDiff && !curDiff.binary ? { wcPath: path, file: focusItem.s.path } : null" />
          </div>
          <DiffPanel :path="path" :file="focusItem.s.path" :mode="narrow ? 'inline' : 'split'" :stamp="stamp" :locate="locateProp" @loaded="curDiff = $event" />
        </template>
        <template v-else-if="firstLoad">
          <div class="cm-dh" aria-busy="true">
            <Skeleton shape="sq" />
            <div class="cm-dt"><div class="ws-sk-fn"><Skeleton :w="190" :h="13" /></div><div class="ws-sk-fp"><Skeleton class="soft" :w="260" :h="9" /></div></div>
            <Skeleton :w="52" :h="12" class="soft" />
          </div>
          <DiffSkeleton :mode="narrow ? 'inline' : 'split'" :rows="22" />
        </template>
        <div v-else class="cm-nofocus">{{ t("选择一个文件查看差异") }}</div>
      </section>

      <!-- 右：提交说明、提交前检查、提交 -->
      <section :class="['paper', 'cm-msg', { 'cm-lock': locked }]">
        <div class="cm-msg-body">
          <div class="cm-mh">
            <b>{{ t("提交说明") }}</b><span class="grow" />
            <span v-if="draftKept || (rej && revRec)" class="tag neu">{{ t("已保留草稿") }}</span>
            <span v-else-if="autoFilled" class="tag pri">{{ t("已自动填写") }}</span>
            <span v-else-if="msgHint" class="hint">{{ msgHint }}</span>
          </div>
          <div v-if="cs.error" class="cm-note" role="alert">
            <CircleAlert class="ic" />
            <span class="t">
              <b>{{ cs.error.kind === "out_of_date" ? t('提交失败，文件版本过旧，请先更新再提交') : t('提交失败') }}</b>
              <span class="raw">{{ cs.error.message }}</span>
              <button v-if="UNREACH_RE.test(cs.error.message)" type="button" class="link-btn" @click="rl.open()">{{ t("修改服务器地址…") }}</button>
              <button v-if="isSshKind(cs.error.kind)" type="button" class="link-btn" @click="access.showSsh(cs.error, requestSubmit)">{{ t("看原因和办法") }}</button>
            </span>
            <button type="button" class="x" :aria-label="t('关闭')" @click="cs.error = null"><X class="ic" /></button>
          </div>
          <div v-if="rej" class="note red rej-n" role="alert">
            <ShieldX class="ic" />
            <span class="t">
              <b>{{ t("服务器拒绝了这次提交") }}</b>
              <span>{{ rej.kind === "authz" ? t('没有这个目录的写权限。') : rej.fault ? faultText(rej.fault) : notAllowedText(rej.hookName, branch || t('这里')) }}{{ revRec ? t('撤销结果还在工作副本里。') : t('说明和合并结果都还在。') }}</span>
              <button type="button" class="link-btn" @click="mg.rejDlg.open = true">{{ t("查看原因") }}</button>
            </span>
          </div>
          <div v-if="mrec && mrec.mergeinfo" class="note info mi-n">
            <Merge class="ic" />
            <span>{{ narrow ? t('改动里有合并信息（svn:mergeinfo），是 svn 记录合并历史用的，一般不用动。') : t('改动里有一项「合并信息」（svn:mergeinfo），是 svn 记录哪些版本已合并过用的，会随这次合并一起提交，一般不用动。') }}</span>
          </div>
          <div v-if="keptShown.length" class="note info upf-kn">
            <GitCompare class="ic" />
            <span>{{ keptShown.length === 1 ? t('「{name}」更新时选了以本地为准，提交会把服务器上对它的新改动撤掉。', { name: keptShown[0].name }) : t('「{name}」等 {n} 个文件更新时选了以本地为准，提交会把服务器上对它们的新改动撤掉。', { name: keptShown[0].name, n: keptShown.length }) }}</span>
          </div>
          <div :class="['ah-taw', { on: !!issueRule }]">
            <div v-if="issueRule" ref="hlEl" class="ah-hl" aria-hidden="true"><template v-for="(sg, i) in hlSegs" :key="i"><mark v-if="sg.link">{{ sg.text }}</mark><template v-else>{{ sg.text }}</template></template>&#8203;</div>
            <textarea
              ref="area"
              v-model="message"
              :class="['cm-ta selectable', { 'ac-hl': hl, 'ah-ta': !!issueRule }]"
              :placeholder="t('这次改了什么，为什么改')"
              spellcheck="false"
              :disabled="locked"
              @scroll.passive="syncHl"
              @keydown.meta.enter.prevent="requestSubmit"
              @keydown.ctrl.enter.prevent="requestSubmit"
            />
          </div>
          <div v-if="issueRule" class="ah-isr">
            <span class="l">
              <template v-if="issueLinks.length"><Ticket /><span class="muted">{{ t("关联问题单") }}</span><a v-for="m in issueLinks" :key="m.id" class="chip-iss" :href="m.url" rel="noopener" @click.prevent="access.openIssue(m)">{{ m.text }}<ExternalLink /></a></template>
              <span v-else class="muted"><Ticket />{{ exampleId ? t('问题单号写成 {id} 的样子，会自动变成链接', { id: exampleId }) : t('写上问题单号，会自动变成链接') }}</span>
            </span>
            <span class="cm-cnt cnt">{{ t("{n} 字", { n: charCount }) }}</span>
          </div>
          <div v-else class="cm-cnt">{{ t("{n} 字", { n: charCount }) }}</div>
          <div>
            <div class="cm-chk-h"><b>{{ t("提交前检查") }}</b><span class="muted">{{ rulesHint }}</span></div>
            <div class="cm-chk-list">
              <div v-for="r in ruleRows" :key="r.kind" :class="['cm-chk', r.cls]">
                <span class="ci"><RefreshCw v-if="r.cls === 'run'" class="ic spin" /><component :is="r.icon" v-else class="ic" /></span>{{ r.label }}<span class="rs">{{ r.text }}</span>
              </div>
            </div>
          </div>
        </div>
        <div class="cm-foot">
          <TransferCard v-if="xs" :session="xs" @next="nextCommit" @again="againCommit" />
          <template v-else>
          <div class="cm-sum">{{ firstLoad ? t('正在读取改动…') : checked.length ? scope : t('还没有选择文件，勾选左侧要提交的文件') }}</div>
          <Btn class="cm-submit" variant="primary" :loading="cs.submitting || checking" :disabled="!canSubmit" dim @click="requestSubmit">
            <Upload v-if="!cs.submitting && !checking" class="ic" />{{ cs.submitting ? t('正在提交…') : checking ? t('正在检查…') : firstLoad ? t('提交') : t('提交 {n} 个文件', { n: checked.length }) }}
          </Btn>
          </template>
        </div>
      </section>
    </template>
  </div>

  <DragLayer v-if="drag" :drag="drag" />
  <PrecommitReview
    :open="cs.stage === 'review'"
    :findings="remaining"
    :handled="cs.removed.length > 0"
    :group-open="cs.groupOpen"
    :narrow="narrow"
    :file-count="checked.length"
    :scope="counts"
    :branch="branch"
    :busy="working"
    @close="closeReview"
    @locate="locateFinding"
    @uncheck="uncheckFinding"
    @add="addFinding"
    @force="forceSubmit"
    @toggle="toggleGroup"
  />
  <PrecommitConfirm
    :open="cs.stage === 'confirm'"
    :findings="remaining"
    :file-count="checked.length"
    :branch="branch"
    :narrow="narrow"
    :added-files="addedPaths"
    @back="cs.stage = 'review'"
    @confirm="confirmSubmit"
  />
  <MovePicker :open="!!picker" :ids="picker?.ids ?? []" :x="picker?.x ?? 0" :y="picker?.y ?? 0" @close="picker = null" @done="picker = null" />
  <PrecommitFailed :open="cs.stage === 'failed'" :error="cs.checkError" :file-count="checked.length" :branch="branch" :narrow="narrow" @cancel="cs.stage = 'idle'" @skip="skipCheck" @retry="retryCheck" />
</template>

<style>
/* English is longer than Chinese: these rules only apply to it. */
html[lang="en"] .cm-sech .ct { white-space: nowrap; }
</style>
