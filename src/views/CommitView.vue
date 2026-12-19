<script setup lang="ts">
import { ArrowDownToLine, Check, ChevronDown, CircleAlert, CircleCheck, Folder, History, ListChecks, RefreshCw, ScanSearch, ShieldAlert, Upload, X } from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { runWithAuth } from "../api/runWithAuth";
import { onSvnProgress, svnAdd, svnCancel, svnCommit, svnMessageHistory, svnPrecommitCheck, toCommandError } from "../api/svn";
import type { DiffFile, SvnStatus } from "../api/types";
import PrecommitConfirm from "../components/commit/PrecommitConfirm.vue";
import PrecommitFailed from "../components/commit/PrecommitFailed.vue";
import PrecommitReview from "../components/commit/PrecommitReview.vue";
import DiffPanel from "../components/diff/DiffPanel.vue";
import type { DiffLocate } from "../components/diff/rows";
import PageTop from "../components/layout/PageTop.vue";
import Banner from "../components/ui/Banner.vue";
import Btn from "../components/ui/Btn.vue";
import EmptyState from "../components/ui/EmptyState.vue";
import ErrorState from "../components/ui/ErrorState.vue";
import FileStat from "../components/ui/FileStat.vue";
import ProgressBar from "../components/ui/ProgressBar.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import StatusBadge from "../components/ui/StatusBadge.vue";
import { useCommitStore, type PcFinding } from "../stores/commit";
import { useConflictStore } from "../stores/conflict";
import { useWsViewStore } from "../stores/wsView";
import { useToastStore } from "../stores/toast";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";
import { useNarrow } from "../composables/useNarrow";
import { badgeKind, categoryOf, isCommitable, splitPath, type Cat } from "../utils/wc";

const router = useRouter();
const ws = useWorkspaceStore();
const wc = useWcStore();
const cs = useCommitStore();
const cf = useConflictStore();
const wsView = useWsViewStore();
const toast = useToastStore();

const path = computed(() => ws.currentPath ?? "");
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
const items = computed<Item[]>(() => {
  const out: Item[] = [];
  for (const s of snap.value?.items ?? []) {
    const cat = categoryOf(s);
    if (cat) out.push({ s, cat, ...splitPath(s.path) });
  }
  return out;
});
const commitable = computed(() => items.value.filter((i) => isCommitable(i.cat)));
const blocked = computed(() => items.value.filter((i) => !isCommitable(i.cat)).sort((a, b) => ORDER[a.cat] - ORDER[b.cat]));
const ORDER: Record<Cat, number> = { conflict: 0, untracked: 1, missing: 2, modified: 3, added: 4 };

const uncheckedSet = computed(() => new Set(cs.unchecked[path.value] ?? []));
const checked = computed(() => commitable.value.filter((i) => !uncheckedSet.value.has(i.s.path)));
const isChecked = (p: string) => !uncheckedSet.value.has(p);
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
watch(snap, () => stamp.value++);
const focusStat = computed(() => (focusItem.value ? snap.value?.stats[focusItem.value.s.path] ?? null : null));
const miniH = computed(() => (narrow.value ? 158 : cs.error ? 208 : 250));

// ---- message ----
const message = computed({
  get: () => cs.draft(path.value),
  set: (v: string) => cs.setDraft(path.value, v),
});
const area = ref<HTMLTextAreaElement | null>(null);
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
  return [mod && `修改 ${mod}`, add && `新增 ${add}`, del && `删除 ${del}`].filter(Boolean).join("，");
});
const scope = computed(() => {
  const parts = [counts.value];
  if (branch.value) parts.push(`提交到 ${branch.value}`);
  const text = parts.filter(Boolean).join("，");
  return conflictCount.value ? `${text}；${conflictCount.value} 个冲突文件须先解决后才能提交` : text;
});

async function submit() {
  if (!canSubmit.value) return;
  const files = checked.value.map((i) => i.s.path);
  cs.submitting = true;
  cs.progress = null;
  cs.error = null;
  let off: (() => void) | null = null;
  try {
    off = await onSvnProgress((p) => {
      if (p.op === "commit" && cs.submitting) cs.progress = p;
    });
    const res = await runWithAuth((c) => svnCommit(path.value, files, message.value.replace(/\s+$/, ""), c));
    toast.success(`已提交 r${res.revision}`, 3000);
    cs.resetCheck();
    cs.setDraft(path.value, "");
    cs.setUnchecked(path.value, []);
    cs.historyOpen = false;
    await wc.refresh(path.value);
  } catch (e) {
    const err = toCommandError(e);
    if (err.kind !== "auth_required" && err.kind !== "cert_untrusted" && err.kind !== "cancelled") cs.error = err;
  } finally {
    off?.();
    cs.submitting = false;
    cs.progress = null;
  }
}

// ---- pre-commit check: local rules run before the real commit ----
let checkSeq = 0;
let triggerEl: HTMLElement | null = null;
const cancelBtn = ref<{ $el: HTMLElement } | null>(null);
const addedPaths = computed(() => checked.value.filter((i) => i.cat === "added").map((i) => i.s.path));
const checkedPaths = computed(() => new Set(checked.value.map((i) => i.s.path)));
const commitablePaths = computed(() => new Set(commitable.value.map((i) => i.s.path)));
/** Reminders still open: not handled in the review layer, and still about files that will be committed. */
const remaining = computed<PcFinding[]>(() =>
  cs.findings.filter((f) => !cs.removed.includes(f.id) && (f.kind === "unadded" ? !commitablePaths.value.has(f.file) : checkedPaths.value.has(f.file))),
);
const working = ref<number[]>([]);

/** Click "提交", Cmd/Ctrl+Enter: scan first; a clean result goes straight on to the commit. */
function requestSubmit() {
  if (!canSubmit.value || cs.stage !== "idle") return;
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
  void nextTick(() => cancelBtn.value?.$el?.focus());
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
  cs.locate = { file: f.file, line: f.line, kind: f.kind, rule: f.rule };
  cs.focus = f.file;
  cs.stage = "idle";
  const open = new Set(shut.value);
  for (const k of shut.value) if (f.file.startsWith(k + "/")) open.delete(k);
  shut.value = open;
  void nextTick(() => document.querySelector(".c-left .trow.focus")?.scrollIntoView({ block: "nearest" }));
}
const showBanner = computed(() => cs.locate !== null && remaining.value.length > 0);
const locateProp = computed<DiffLocate | null>(() => {
  const l = cs.locate;
  if (!l || !focusItem.value || l.file !== focusItem.value.s.path) return null;
  const text = l.kind === "secret" ? "疑似密钥：新增行疑似包含写死的密钥或凭证" : `调试代码：新增行包含 ${l.rule ?? "调试输出"}`;
  return { line: l.line, kind: l.kind, text };
});
const locateName = computed(() => (cs.locate ? splitPath(cs.locate.file).name : ""));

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
    const target = el?.isConnected && !(el as HTMLButtonElement).disabled ? el : document.querySelector<HTMLElement>(".c-foot .btn.primary");
    target?.focus();
  },
);

// ---- commit progress (from svn's own output) ----
// Preparing is quick, uploading file content is the long part, finalizing waits on the server.
const commitPct = computed<number | null>(() => {
  const p = cs.progress;
  if (!p || p.phase === "finalize") return null;
  const total = Math.max(1, p.files_total ?? 1);
  const ratio = Math.min(1, (p.files_done ?? 0) / total);
  return p.phase === "prepare" ? Math.round(ratio * 10) : Math.round(10 + ratio * 88);
});
const commitStep = computed(() => {
  const p = cs.progress;
  if (!p) return "正在连接服务器";
  if (p.phase === "finalize") return "文件已上传，正在服务器上完成提交";
  const count = `${p.files_done ?? 0} / ${p.files_total ?? 0}`;
  return p.phase === "transmit" ? `正在上传文件内容 ${count}` : `正在整理文件 ${count}`;
});

async function updateThenCommit() {
  const res = await wc.runUpdate(path.value);
  if (!res) return;
  cs.error = null;
  if (res.conflicts.length) void router.push("/workspace");
  else toast.success(`已更新到 r${res.revision}`);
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
const history = ref<string[]>([]);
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
  if (cs.historyOpen && !(e.target as HTMLElement).closest(".popover, .hist-btn")) cs.historyOpen = false;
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

const subText = computed(() => {
  const u = ws.current?.url ?? "";
  return narrow.value ? u.split("/").slice(-2).join("/") : u;
});
const updatingText = computed(() => `正在更新到最新版本，已接收 ${wc.updating?.filesDone ?? 0} 个文件`);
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
  return kind === "tree" ? "树冲突" : kind === "property" ? "属性冲突" : kind === "binary" ? "二进制冲突" : "文本冲突";
}
function goResolve(file: string) {
  wsView.filter = "conflict";
  wsView.search = "";
  wsView.selected = [file];
  wsView.focus = file;
  wsView.anchor = file;
  void router.push("/workspace");
}
const reasonOf = (cat: Cat) =>
  cat === "conflict" ? ["有冲突，解决后才能提交", "有冲突"] : cat === "untracked" ? ["未加入版本控制", "未加入"] : ["文件已缺失", "已缺失"];
</script>

<template>
  <PageTop title="提交" :sub="subText">
    <Btn :disabled="locked || commitable.length === 0" dim @click="setChecked(commitable.map((i) => i.s.path), true)"><Check class="ic sm" />全选可提交项</Btn>
    <Btn :class="['hist-btn', { active: cs.historyOpen }]" :disabled="locked" dim @click="toggleHistory"><History :class="['ic sm', { 'tint-blue': cs.historyOpen }]" />历史说明</Btn>
  </PageTop>

  <Transition name="pop">
    <div v-if="cs.historyOpen" class="popover" role="listbox">
      <div class="pop-h"><span>最近提交说明</span><span>点击填入</span></div>
      <div v-if="history.length === 0" class="pop-empty">暂无历史提交说明</div>
      <button v-for="(h, i) in history" :key="i" type="button" class="pop-item" role="option" @click="fillFrom(h)">
        <div class="pop-msg">{{ h }}</div>
      </button>
    </div>
  </Transition>

  <!-- 更新中 / 提交失败提示条 -->
  <template v-if="updating">
    <Banner kind="info"><RefreshCw class="ic sm tint-blue spin" /><span>{{ updatingText }}</span></Banner>
    <ProgressBar />
  </template>
  <Banner v-else-if="cs.error" kind="err">
    <CircleAlert class="ic md tint-red" />
    <div class="banner-col">
      <div class="banner-title">{{ cs.error.kind === "out_of_date" ? "提交失败，文件版本过旧，请先更新再提交" : "提交失败" }}</div>
      <div class="banner-code mono trunc">{{ cs.error.message }}</div>
    </div>
    <Btn v-if="cs.error.kind === 'out_of_date'" variant="primary" @click="updateThenCommit"><ArrowDownToLine class="ic sm inv" />更新</Btn>
    <button type="button" class="banner-close" aria-label="关闭" @click="cs.error = null"><X class="ic sm tint-red" /></button>
  </Banner>

  <!-- 提交前检查：查看位置后的上下文条 -->
  <Banner v-if="showBanner" kind="warn" class="pk-banner">
    <ShieldAlert class="ic sm tint-amber" />
    <span class="banner-title">{{ narrow ? `还有 ${remaining.length} 处提醒` : `提交前检查还有 ${remaining.length} 处提醒` }}</span>
    <span class="banner-loc trunc">
      <template v-if="narrow"><span class="mono">{{ locateName }}:{{ cs.locate?.line }}</span></template>
      <template v-else>当前定位：<span class="mono">{{ locateName }}</span> 第 {{ cs.locate?.line }} 行</template>
    </span>
    <span class="grow" />
    <Btn class="sm" :disabled="locked || checked.length === 0" dim @click="startCheck(true)"><RefreshCw class="ic sm" />重新检查</Btn>
    <Btn class="sm" @click="cs.stage = 'review'"><ListChecks class="ic sm" />查看全部提醒</Btn>
    <button type="button" class="banner-close" aria-label="关闭" @click="cs.locate = null"><X class="ic sm" /></button>
  </Banner>

  <!-- 状态页 -->
  <template v-if="error">
    <ErrorState title="读取工作副本状态失败" :detail="error.message">
      <Btn v-if="error.kind === 'locked'" variant="primary" @click="cleanupThenRefresh">清理（cleanup）</Btn>
      <Btn :variant="error.kind === 'locked' ? 'default' : 'primary'" @click="wc.refresh(path)"><RefreshCw class="ic sm" />重试</Btn>
    </ErrorState>
  </template>
  <EmptyState v-else-if="!firstLoad && items.length === 0" title="没有可提交的文件" desc="当前工作副本没有待提交的改动。" tone="ok">
    <template #icon><CircleCheck class="ic lg tint-green" /></template>
    <div v-if="snap?.revision != null" class="state-rev"><span>当前版本</span><span class="mono" style="font-weight: 700; color: var(--ink)">r{{ snap.revision }}</span></div>
  </EmptyState>
  <EmptyState v-else-if="!firstLoad && commitable.length === 0" title="没有可提交的文件" :desc="`有 ${blocked.length} 个文件暂时不能提交，可以先到工作区处理。`">
    <Btn @click="router.push('/workspace')">去工作区</Btn>
  </EmptyState>

  <div v-else class="commit">
    <section :class="['c-left', { 'dim-lock': locked }]">
      <div class="pane-h"><span>要提交的文件</span><span v-if="!firstLoad" class="muted">已选 {{ checked.length }} / {{ commitable.length }}</span></div>
      <div v-if="firstLoad" class="tree">
        <div v-for="w in [180, 150, 200, 170]" :key="w" class="trow"><Skeleton shape="sq" /><Skeleton :w="w" /></div>
      </div>
      <div v-else class="c-scroll">
        <div class="tree">
          <template v-for="r in rows" :key="r.kind + ':' + r.key">
            <div v-if="r.kind === 'dir'" class="tree-dir" :style="{ '--d': r.depth }" :title="r.key">
              <button type="button" :class="['chev', { shut: shut.has(r.key) }]" :aria-label="shut.has(r.key) ? '展开' : '折叠'" @click="toggleShut(r.key)"><ChevronDown class="ic sm" /></button>
              <button type="button" :class="['cb', { on: dirState(r) === 'on', half: dirState(r) === 'half' }]" role="checkbox" :aria-checked="dirState(r) === 'half' ? 'mixed' : dirState(r) === 'on'" @click="setChecked(r.paths, dirState(r) !== 'on')">
                <Check v-if="dirState(r) === 'on'" class="ic inv xs" />
              </button>
              <Folder class="ic sm" /><span class="mono trunc d-name" @click="r.self && (cs.focus = r.self.s.path)">{{ r.label }}</span>
              <StatusBadge v-if="r.self" :kind="badgeKind(r.self.s)" />
            </div>
            <div v-else :class="['trow', { focus: cs.focus === r.item.s.path }]" :style="{ '--d': r.depth }" :title="r.root ? '工作副本根目录' : r.item.s.path" @click="cs.focus = r.item.s.path">
              <button type="button" :class="['cb', { on: isChecked(r.item.s.path) }]" role="checkbox" :aria-checked="isChecked(r.item.s.path)" @click.stop="setChecked([r.item.s.path], !isChecked(r.item.s.path))">
                <Check v-if="isChecked(r.item.s.path)" class="ic inv xs" />
              </button>
              <StatusBadge :kind="badgeKind(r.item.s)" />
              <span class="t-name trunc">{{ r.root ? "." : r.item.name }}</span>
              <span v-if="r.root" class="mono dim">根目录</span>
            </div>
          </template>
        </div>
        <template v-if="blocked.length">
          <div class="pane-h sub"><span>不能提交</span><span class="muted">{{ conflictCount ? `${blocked.length}（其中 ${conflictCount} 个有冲突）` : blocked.length }}</span></div>
          <div class="tree">
            <div v-for="b in blocked" :key="b.s.path" :class="['trow off', { 'conflict-row': b.cat === 'conflict' }]" :title="b.s.path">
              <span class="cb dis" />
              <StatusBadge :kind="badgeKind(b.s)" />
              <span :class="['t-name trunc', { mono: b.s.prop_status === 'conflicted' && b.s.status_code !== 'conflicted' && b.name === b.s.path }]">{{ b.name }}</span>
              <span v-if="b.cat === 'conflict'" class="reason">{{ conflictReason(b.s) }}</span>
              <span v-else class="reason"><span class="r-full">{{ reasonOf(b.cat)[0] }}</span><span class="r-short">{{ reasonOf(b.cat)[1] }}</span></span>
              <button v-if="b.cat === 'conflict' && !locked" type="button" class="link-btn" @click.stop="goResolve(b.s.path)">去解决</button>
              <button v-if="b.cat === 'untracked' && !locked" type="button" class="link-btn" @click.stop="addFile(b.s.path)">加入</button>
            </div>
          </div>
        </template>
      </div>
    </section>

    <section class="c-right" :style="{ '--mini-h': miniH + 'px' }">
      <template v-if="focusItem">
        <div class="dhead">
          <StatusBadge :kind="badgeKind(focusItem.s)" /><span class="dh-name">{{ focusItem.name }}</span><span class="dh-dir mono trunc">{{ focusItem.dir }}</span><span class="grow" />
          <FileStat :stat="focusStat" />
        </div>
        <DiffPanel :path="path" :file="focusItem.s.path" :mode="narrow ? 'inline' : 'split'" compact :stamp="stamp" :locate="locateProp" @loaded="curDiff = $event" />
      </template>
      <div v-else class="no-focus">{{ firstLoad ? "" : "选择一个文件查看差异" }}</div>

      <div class="msg">
        <div class="pane-h flat">
          <span>提交说明</span>
          <span v-if="checking" class="hint">检查期间已锁定</span>
          <span v-else-if="cs.submitting" class="hint">提交期间已锁定</span>
          <span v-else-if="cs.error && message" class="hint">已保留草稿</span>
        </div>
        <textarea
          ref="area"
          v-model="message"
          class="textarea selectable"
          placeholder="填写本次提交的原因和改动摘要"
          spellcheck="false"
          :disabled="locked"
          @keydown.meta.enter.prevent="requestSubmit"
          @keydown.ctrl.enter.prevent="requestSubmit"
        />
      </div>

      <div :class="['c-foot-wrap', { 'pk-checking': checking }]">
        <ProgressBar v-if="checking" />
        <ProgressBar v-else-if="cs.submitting" :value="commitPct" />
        <div class="c-foot">
          <div class="scope">
            <template v-if="checking">
              <span class="scope-main"><ScanSearch class="ic sm tint-blue" />正在本机检查 {{ checked.length }} 个文件</span>
              <span class="muted trunc">{{ narrow ? "检查新增改动、大文件与同目录未加入文件" : "检查新增改动中的调试代码、疑似密钥、大文件与同目录未加入文件" }}</span>
            </template>
            <template v-else-if="cs.submitting">
              <span class="scope-main">正在提交 {{ checked.length }} 个文件<template v-if="commitPct != null">（{{ commitPct }}%）</template></span>
              <span class="muted trunc" :title="cs.progress?.phase === 'prepare' ? cs.progress.line : undefined">{{ commitStep }}<template v-if="cs.progress?.phase === 'prepare' && cs.progress.line"><span class="r-full">：<span class="mono">{{ cs.progress.line }}</span></span></template></span>
            </template>
            <template v-else-if="checked.length">
              <span class="scope-main">将提交 {{ checked.length }} 个文件</span>
              <span class="muted">{{ scope }}</span>
            </template>
            <template v-else>
              <span class="scope-main">还没有选择文件</span>
              <span class="muted">勾选左侧要提交的文件</span>
            </template>
          </div>
          <div v-if="checking" class="pk-foot-acts">
            <Btn ref="cancelBtn" size="lg" @click="cancelCheck">取消</Btn>
            <Btn variant="primary" size="lg" loading>正在检查…</Btn>
          </div>
          <Btn v-else variant="primary" size="lg" :loading="cs.submitting" :disabled="!canSubmit" dim @click="requestSubmit">
            <Upload v-if="!cs.submitting" class="ic sm inv" />{{ cs.submitting ? "正在提交…" : `提交 ${checked.length} 个文件` }}
          </Btn>
        </div>
      </div>
    </section>
  </div>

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
  <PrecommitFailed :open="cs.stage === 'failed'" :error="cs.checkError" :file-count="checked.length" :branch="branch" :narrow="narrow" @cancel="cs.stage = 'idle'" @skip="skipCheck" @retry="retryCheck" />
</template>
