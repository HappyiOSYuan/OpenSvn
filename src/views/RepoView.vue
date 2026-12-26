<script setup lang="ts">
import { t } from "../i18n";
import {
  ExternalLink,
  ArrowUp,
  ChevronRight,
  CircleAlert,
  Copy,
  CopyPlus,
  Database,
  Ellipsis,
  FileDown,
  Folder,
  FolderDown,
  FolderInput,
  FolderOpen,
  FolderPlus,
  FolderTree,
  GitBranchPlus,
  History,
  Link2,
  Lock,
  LockOpen,
  Pencil,
  RefreshCw,
  Search,
  Trash2,
  Upload,
  X,
} from "lucide-vue-next";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { openDialog as pickFolder } from "../api/bridge";
import RepoInspector from "../components/repo/RepoInspector.vue";
import RepoRevPop from "../components/repo/RepoRevPop.vue";
import FilesMenu, { type FMenuItem } from "../components/files/FilesMenu.vue";
import Btn from "../components/ui/Btn.vue";
import ErrorState from "../components/ui/ErrorState.vue";
import Skeleton from "../components/ui/Skeleton.vue";
import { useNarrow } from "../composables/useNarrow";
import { useRepoStore, type Row } from "../stores/repo";
import { usePodStore } from "../stores/pod";
import { useExtrasStore, type QlItem } from "../stores/extras";
import { fmtSize, fmtWhen, nameOf, parentOf } from "../utils/files";
import { ancestorsFrom, fileIcon, isBranchLayer } from "../utils/repo";
import "../styles/repo.css";

const repo = useRepoStore();
const pod = usePodStore();
const route = useRoute();
const narrow = useNarrow();

const ROW = 30;
const scroller = ref<HTMLElement | null>(null);
const scrollTop = ref(0);
const viewH = ref(600);
const menu = ref<{ x: number; y: number; items: () => FMenuItem[] } | null>(null);
/** Worked out again when the language changes, so the open menu follows it. */
const menuItems = computed(() => (menu.value ? menu.value.items() : []));
const moreBtn = ref<HTMLElement | null>(null);

const b = computed(() => repo.current);
const past = computed(() => repo.past);

onMounted(async () => {
  if (!repo.loaded) await repo.loadBookmarks();
  if (!repo.current) {
    const last = localStorage.getItem("opensvn.repoLast");
    const pick = repo.shown.find((x) => x.id === last) ?? repo.shown[0];
    if (pick) await repo.openBookmark(pick.id);
  }
  measure();
});
watch(
  () => route.name,
  () => nextTick(measure),
);

// ---- virtual rows ----
const total = computed(() => repo.rows.length * ROW);
const slice = computed(() => {
  const n = repo.rows.length;
  const a = Math.max(0, Math.floor(scrollTop.value / ROW) - 8);
  const z = Math.min(n, Math.ceil((scrollTop.value + viewH.value) / ROW) + 8);
  const out: { r: Row; i: number }[] = [];
  for (let i = a; i < z; i++) out.push({ r: repo.rows[i], i });
  return out;
});
function measure() {
  const el = scroller.value;
  if (!el) return;
  scrollTop.value = el.scrollTop;
  viewH.value = el.clientHeight || viewH.value;
}
let ro: ResizeObserver | null = null;
watch(scroller, (el) => {
  ro?.disconnect();
  if (el) {
    ro = new ResizeObserver(measure);
    ro.observe(el);
    measure();
  }
});
onBeforeUnmount(() => ro?.disconnect());

function scrollToPath(p: string) {
  const i = repo.rows.findIndex((r) => r.t === "item" && r.path === p);
  const el = scroller.value;
  if (i < 0 || !el) return;
  const top = i * ROW;
  if (top < el.scrollTop) el.scrollTop = top;
  else if (top + ROW > el.scrollTop + el.clientHeight) el.scrollTop = top + ROW - el.clientHeight + 4;
}
watch(
  () => repo.hi,
  (p) => p && nextTick(() => scrollToPath(p)),
);
watch(
  () => repo.dir,
  () => {
    if (scroller.value) scroller.value.scrollTop = 0;
    scrollTop.value = 0;
  },
);

// ---- crumbs ----
const crumbs = computed(() => ancestorsFrom(repo.dir));
const shownCrumbs = computed(() => {
  const max = narrow.value ? 2 : 4;
  const all = crumbs.value;
  return all.length > max ? { hidden: all.slice(0, all.length - max), list: all.slice(all.length - max) } : { hidden: [] as string[], list: all };
});
function hiddenMenu(e: MouseEvent) {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  menu.value = { x: r.left, y: r.bottom + 4, items: () => shownCrumbs.value.hidden.map((p) => ({ label: nameOf(p), run: () => void repo.cd(p) })) };
}

// ---- row helpers ----
const isSel = (p: string) => repo.sel === p || repo.multi.includes(p);
function rowClick(e: MouseEvent, r: Extract<Row, { t: "item" }>) {
  if (drag.value?.moved) return;
  repo.select(r.path, { additive: e.metaKey || e.ctrlKey, range: e.shiftKey });
}
function rowDbl(r: Extract<Row, { t: "item" }>) {
  if (r.e.kind === "dir") void repo.cd(r.path);
  else repo.setWide("pv");
}
function lockText(e: Extract<Row, { t: "item" }>["e"]) {
  return e.lock ? e.lock.owner : "";
}
const pastTip = () => t("在看过去的版本，不能在这里改。回到最新后再操作。");

// ---- menus ----
function rowItems(r: Extract<Row, { t: "item" }>): FMenuItem[] {
  const e = r.e;
  const dis = past.value ? { disabled: true, why: pastTip(), sub: t("在看过去的版本") } : {};
  const p = r.path;
  const multi = repo.multi.length > 1 && repo.multi.includes(p);
  const paths = multi ? repo.multi : [p];
  const items: FMenuItem[] = [];
  if (!multi) {
    if (e.kind === "dir") {
      items.push({ label: t("打开"), run: () => void repo.cd(p) });
      items.push({ label: t("检出…"), icon: FolderDown, run: () => repo.openCheckout(p) });
      items.push({ label: t("导出…"), icon: FileDown, run: () => exportAt(p, false) });
      items.push({ sep: true });
      items.push({ label: t("在里面新建目录"), icon: FolderPlus, ...dis, run: () => repo.startMkdir(p) });
      items.push({ label: t("导入到这里…"), icon: FolderInput, ...dis, run: () => void importTo(p) });
    } else {
      items.push({ label: t("预览"), run: () => repo.setWide("pv") });
      items.push({ label: t("快速查看"), kb: t("空格"), run: () => quickLook(p) });
      items.push({ label: t("用默认程序打开"), icon: ExternalLink, run: () => void repo.openWithApp([p]) });
      items.push({ label: t("导出…"), icon: FileDown, run: () => exportAt(p, true) });
      items.push({ label: t("逐行追溯"), run: () => repo.setWide("blame") });
      items.push({ sep: true });
      items.push(
        e.lock
          ? { label: t("解锁…"), icon: LockOpen, ...dis, run: () => (repo.dlg = { kind: "break", path: p, owner: e.lock!.owner, comment: e.lock!.comment ?? "" }) }
          : { label: t("加锁…"), icon: Lock, ...dis, run: () => (repo.dlg = { kind: "lock", path: p }) },
      );
    }
    items.push({ sep: true });
    items.push({ label: t("复制地址"), icon: Link2, run: () => void repo.copyUrl(p) });
    items.push({ sep: true });
    items.push({ label: t("改名…"), icon: Pencil, kb: "Enter", ...dis, run: () => repo.startRename(p) });
  }
  if (multi) {
    const files = paths.filter((x) => repo.itemRows.some((q) => q.path === x && q.e.kind === "file"));
    if (files.length) items.push({ label: t("用默认程序打开 {n} 个文件", { n: files.length }), icon: ExternalLink, run: () => void repo.openWithApp(files) });
  }
  items.push({ label: t("移动到…"), icon: FolderInput, ...dis, run: () => (repo.dlg = { kind: "move", paths, dest: null, copy: false }) });
  if (!multi && isBranchLayer(p)) items.push({ label: t("新建分支或标签…"), icon: GitBranchPlus, sub: t("从 {name} 复制，在服务器上完成", { name: nameOf(p) }), run: () => (repo.dlg = { kind: "copy", path: p, as: "branch" }) });
  else items.push({ label: t("复制到…"), icon: CopyPlus, run: () => (multi || past.value ? (repo.dlg = { kind: "move", paths, dest: null, copy: true }) : (repo.dlg = { kind: "copy", path: p, as: "copy" })) });
  items.push({ sep: true });
  items.push({ label: t("删除…"), icon: Trash2, danger: true, ...dis, run: () => (repo.dlg = { kind: "delete", paths }) });
  return items;
}
function rowMenu(ev: MouseEvent, r: Extract<Row, { t: "item" }>) {
  ev.preventDefault();
  if (!isSel(r.path)) repo.select(r.path);
  menu.value = { x: ev.clientX, y: ev.clientY, items: () => rowItems(r) };
}
function inspMenu(x: number, y: number) {
  const r = repo.itemRows.find((q) => q.path === repo.sel);
  if (r) menu.value = { x, y, items: () => rowItems(r) };
}
function blankMenu(ev: MouseEvent) {
  if ((ev.target as HTMLElement).closest(".rb-r")) return;
  ev.preventDefault();
  repo.select(null);
  menu.value = {
    x: ev.clientX,
    y: ev.clientY,
    items: () => [
      { label: t("新建目录"), icon: FolderPlus, disabled: past.value, why: pastTip(), run: () => mkHere() },
      { label: t("导入…"), icon: FolderInput, disabled: past.value, why: pastTip(), run: () => void importTo(repo.dir) },
      { sep: true },
      { label: t("导出…"), icon: FileDown, run: () => exportAt(repo.dir, false) },
      { label: t("检出…"), icon: FolderDown, run: () => repo.openCheckout(repo.dir) },
      { sep: true },
      { label: t("复制地址"), icon: Link2, run: () => void repo.copyUrl(repo.dir) },
    ],
  };
}
function openMore() {
  const r = moreBtn.value?.getBoundingClientRect();
  if (!r) return;
  menu.value = {
    x: r.right - 200,
    y: r.bottom + 6,
    items: () => [
      { label: t("复制地址"), icon: Link2, run: () => void repo.copyUrl(repo.dir) },
      { label: t("检出这一层…"), icon: FolderDown, run: () => repo.openCheckout(repo.dir) },
      { label: t("导出这一层…"), icon: FileDown, run: () => exportAt(repo.dir, false) },
      { sep: true },
      { label: t("改名…"), icon: Pencil, run: () => b.value && ((repo.renaming = b.value.id), void 0) },
    ],
  };
}

// ---- export / import ----
function exportAt(p: string, file: boolean) {
  repo.dlg = { kind: "export", url: repo.urlFor(p), file, name: p ? nameOf(p) : b.value ? repo.nameOfBm(b.value) : t("仓库"), rev: past.value ? repo.rev : null, fromHistory: null };
}
async function importTo(dest: string) {
  if (past.value) return;
  const local = await pickFolder({ directory: true, title: t("选择要导入的文件夹") }).catch(() => null);
  const picked = Array.isArray(local) ? local[0] : local;
  if (!picked) return;
  repo.dlg = { kind: "import", dest, local: picked };
}

// ---- drop a folder from the file manager: import ----
let dropDepth = 0;
const isFiles = (e: DragEvent) => !!e.dataTransfer && [...e.dataTransfer.types].includes("Files");
function dropEnter(e: DragEvent) {
  if (!isFiles(e)) return;
  e.preventDefault();
  dropDepth++;
  repo.dropping = true;
}
function dropOver(e: DragEvent) {
  if (!isFiles(e)) return;
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = past.value ? "none" : "copy";
}
function dropLeave(e: DragEvent) {
  if (!isFiles(e)) return;
  dropDepth = Math.max(0, dropDepth - 1);
  if (dropDepth === 0) repo.dropping = false;
}
function dropDrop(e: DragEvent) {
  if (!isFiles(e)) return;
  e.preventDefault();
  dropDepth = 0;
  repo.dropping = false;
  if (past.value) return;
  const f = e.dataTransfer?.files?.[0];
  const entry = e.dataTransfer?.items?.[0]?.webkitGetAsEntry?.();
  if (!f) return;
  if (entry && !entry.isDirectory) {
    pod.result({ wcPath: null, tone: "info", title: () => t("这里只能导入文件夹"), sub: () => t("把整个文件夹拖进来"), ttl: 4000 });
    return;
  }
  const local = window.opensvn?.pathForFile?.(f) || "";
  if (local) repo.dlg = { kind: "import", dest: repo.dir, local };
}

// ---- quick look (space) ----
const extras = useExtrasStore();
function quickLook(at?: string) {
  const items: QlItem[] = [];
  let index = 0;
  for (const r of repo.itemRows) {
    if (r.e.kind === "dir") continue;
    if (r.path === (at ?? repo.sel)) index = items.length;
    items.push({ id: r.path, name: r.e.name, remote: { url: repo.urlFor(r.path), rev: repo.past ? repo.rev : null, headRev: repo.head }, source: repo.past && repo.rev != null ? t("仓库 r{rev}", { rev: repo.rev }) : t("仓库最新版本") });
  }
  void extras.quickLookOpen(items, index);
}

// ---- keys ----
function onKey(e: KeyboardEvent) {
  if (repo.edit) return;
  const items = repo.itemRows;
  const idx = items.findIndex((r) => r.path === repo.sel);
  const mod = e.metaKey || e.ctrlKey;
  const go = (i: number, ev?: { range?: boolean }) => {
    const r = items[Math.max(0, Math.min(items.length - 1, i))];
    if (!r) return;
    repo.select(r.path, { range: ev?.range });
    nextTick(() => scrollToPath(r.path));
  };
  if (e.key === " " && repo.sel && !mod && items[idx]?.e.kind !== "dir") {
    e.preventDefault();
    if (!extras.ql.open) quickLook();
  } else if (e.key === "ArrowDown") (e.preventDefault(), go(idx + 1, { range: e.shiftKey }));
  else if (e.key === "ArrowUp" && !mod) (e.preventDefault(), go(idx < 0 ? 0 : idx - 1, { range: e.shiftKey }));
  else if (e.key === "ArrowUp" && mod) (e.preventDefault(), void repo.up());
  else if (e.key === "ArrowRight" && repo.sel) {
    const r = items[idx];
    if (r?.e.kind === "dir") (e.preventDefault(), r.open ? go(idx + 1) : void repo.toggle(r.path, true));
  } else if (e.key === "ArrowLeft" && repo.sel) {
    const r = items[idx];
    e.preventDefault();
    if (r?.open) void repo.toggle(r.path, false);
    else if (r && r.depth > 0) go(items.findIndex((x) => x.path === parentOf(r.path)));
  } else if (e.key === "Enter" && repo.sel && !mod) {
    e.preventDefault();
    if (navigator.userAgent.includes("Windows")) rowDbl(items[idx]);
    else repo.startRename(repo.sel);
  } else if (e.key === "F2" && repo.sel) (e.preventDefault(), repo.startRename(repo.sel));
  else if (e.key === "o" && mod && repo.selected) (e.preventDefault(), rowDbl(items[idx]));
  else if ((e.key === "Delete" || (e.key === "Backspace" && mod)) && repo.selPaths.length && !past.value) (e.preventDefault(), (repo.dlg = { kind: "delete", paths: [...repo.selPaths] }));
  else if (e.key === "a" && mod) (e.preventDefault(), (repo.multi = items.filter((r) => r.depth === 0).map((r) => r.path)));
  else if (e.key === "Escape") repo.select(null);
}

// ---- inline edit ----
function focusEdit(el: unknown) {
  const inp = el as HTMLInputElement | null;
  if (!inp || inp.dataset.done) return;
  inp.dataset.done = "1";
  inp.focus();
  const v = inp.value;
  const dot = repo.edit?.kind === "rename" && repo.selected?.kind === "file" ? v.lastIndexOf(".") : -1;
  inp.setSelectionRange(0, dot > 0 ? dot : v.length);
}
function edKey(e: KeyboardEvent) {
  if (e.key === "Enter") (e.preventDefault(), repo.submitEdit());
  else if (e.key === "Escape") (e.preventDefault(), e.stopPropagation(), repo.cancelEdit());
  else if (repo.edit && repo.edit.err) repo.edit.err = "";
}

/** 新建目录：选中了展开的目录就建在它里面，否则建在当前这一层。 */
function mkHere() {
  const s = repo.sel;
  const e = s ? repo.entryAt(s) : null;
  repo.startMkdir(s && e?.kind === "dir" && repo.open[s] ? s : undefined);
}

// ---- the commit pop (next to the edit row) ----
const cmtPos = ref({ x: 0, y: 0 });
watch(
  () => repo.cmt,
  async (c) => {
    if (!c) return;
    await nextTick();
    const el = document.querySelector<HTMLElement>(".rb-r.edit");
    if (!el) return;
    const r = el.getBoundingClientRect();
    cmtPos.value = { x: Math.min(window.innerWidth - 356, Math.max(12, r.left + 30)), y: Math.min(window.innerHeight - 250, r.bottom + 6) };
    await nextTick();
    document.querySelector<HTMLTextAreaElement>(".cmt-pop textarea")?.select();
  },
);
function cmtKey(e: KeyboardEvent) {
  if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) (e.preventDefault(), void repo.commitEdit());
  else if (e.key === "Escape") (e.preventDefault(), (repo.cmt = null));
}

// ---- drag to move / copy ----
interface Drag {
  paths: string[];
  x: number;
  y: number;
  sx: number;
  sy: number;
  moved: boolean;
  copy: boolean;
  over: string | null;
  label: string;
  icon: ReturnType<typeof fileIcon>;
}
const drag = ref<Drag | null>(null);
function rowDown(e: PointerEvent, r: Extract<Row, { t: "item" }>) {
  if (e.button !== 0 || past.value || repo.edit) return;
  const paths = repo.multi.length > 1 && repo.multi.includes(r.path) ? [...repo.multi] : [r.path];
  drag.value = { paths, x: e.clientX, y: e.clientY, sx: e.clientX, sy: e.clientY, moved: false, copy: false, over: null, label: paths.length > 1 ? t("{n} 项", { n: paths.length }) : r.e.name, icon: r.e.kind === "dir" ? Folder : fileIcon(r.e.name) };
  window.addEventListener("pointermove", dragMove);
  window.addEventListener("pointerup", dragUp, { once: true });
}
function targetAt(x: number, y: number): string | null {
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop]");
  if (!el) return null;
  const p = el.dataset.drop ?? "";
  const D = drag.value;
  if (!D) return null;
  if (D.paths.some((s) => s === p || p.startsWith(`${s}/`) || parentOf(s) === p)) return null;
  return p === "\u0000root" ? "" : p;
}
function dragMove(e: PointerEvent) {
  const D = drag.value;
  if (!D) return;
  D.x = e.clientX;
  D.y = e.clientY;
  if (!D.moved && Math.hypot(e.clientX - D.sx, e.clientY - D.sy) > 5) D.moved = true;
  if (!D.moved) return;
  D.copy = e.altKey || e.ctrlKey;
  D.over = targetAt(e.clientX, e.clientY);
}
function dragUp(e: PointerEvent) {
  window.removeEventListener("pointermove", dragMove);
  const D = drag.value;
  if (D?.moved) D.over = targetAt(e.clientX, e.clientY);
  if (D?.moved && D.over !== null) {
    repo.dlg = { kind: "move", paths: D.paths, dest: D.over, copy: D.copy };
  }
  window.setTimeout(() => (drag.value = null), 0);
}
onBeforeUnmount(() => window.removeEventListener("pointermove", dragMove));

const subtitle = computed(() => (repo.levelCount === 1 ? t("{n} 项", { n: 1 }) : t("{n} 项", { n: repo.levelCount })));
const placeholder = computed(() => (repo.first ? false : repo.dirs[repo.dir]?.phase === "ready" && !repo.levelCount));
const dirErr = computed(() => (repo.dirs[repo.dir]?.phase === "error" ? repo.dirs[repo.dir].error : null));
const dirDesc = computed(() => {
  const e = dirErr.value;
  if (!e || e.kind !== "authz_denied") return e?.message ?? "";
  const who = e.account || repo.me;
  return who ? t("当前账号 {who}。服务器认得这个账号，但没有给它读这个目录的权限。", { who }) : t("服务器认得这个账号，但没有给它读这个目录的权限。");
});
const filtering = computed(() => repo.q.trim() !== "");
void ArrowUp;
void ChevronRight;
void Copy;
void Upload;
</script>

<template>
  <header class="ws-bar">
    <h1>{{ b ? repo.nameOfBm(b) : t('仓库') }}</h1>
    <div v-if="b" class="rb-crumb" :aria-label="t('路径')">
      <button type="button" class="root" :title="t('仓库根目录')" data-drop="\u0000root" :class="{ 'drop-t': drag?.moved && drag.over === '' }" @click="repo.cd('')"><Database /></button>
      <template v-if="shownCrumbs.hidden.length"><span class="sl">/</span><button type="button" :title="t('更前面的目录')" @click="hiddenMenu"><Ellipsis style="width: 14px; height: 14px; vertical-align: -3px" /></button></template>
      <template v-for="(c, i) in shownCrumbs.list" :key="c">
        <span class="sl">/</span>
        <button type="button" :data-drop="c" :class="{ cur: i === shownCrumbs.list.length - 1, 'drop-t': drag?.moved && drag.over === c }" @click="repo.cd(c)">{{ nameOf(c) }}</button>
      </template>
    </div>
    <span class="ws-sp" />
    <label v-if="b" :class="['field-in', 'ws-search', { filled: repo.q }]">
      <Search class="ic sm" aria-hidden="true" />
      <input v-model="repo.q" type="text" :placeholder="t('在这一层查找')" :aria-label="t('在这一层查找')" />
      <button v-if="repo.q" type="button" class="ws-clr" :aria-label="t('清除查找')" @click="repo.q = ''"><X class="ic xs" /></button>
    </label>
    <RepoRevPop v-if="b" />
    <Btn v-if="b" variant="glass" icon :title="t('刷新')" :loading="repo.dirs[repo.dir]?.refreshing" @click="repo.refresh()"><RefreshCw /></Btn>
    <span v-if="b" ref="moreBtn"><Btn variant="glass" icon :title="t('更多')" @click="openMore"><Ellipsis /></Btn></span>
  </header>

  <div v-if="!b" class="ws-canvas">
    <section class="paper" style="flex: 1">
      <div class="rb-empty" style="position: static; flex: 1">
        <div>
          <div class="ic-box"><FolderTree /></div>
          <h3>{{ repo.loaded && !repo.shown.length ? t('还没有仓库书签') : t('选一个仓库') }}</h3>
          <p>{{ repo.loaded && !repo.shown.length ? t('添加服务器上的仓库地址，不用先检出就能看目录、预览文件、看历史。') : t('在左侧「仓库」里点一个书签。') }}</p>
          <Btn v-if="repo.loaded && !repo.shown.length" variant="primary" style="margin-top: 14px" @click="repo.dlg = { kind: 'bm-add' }">{{ t("添加仓库") }}</Btn>
        </div>
      </div>
    </section>
  </div>

  <div v-else :class="['ws-canvas', 'rb-canvas', { wide: !!repo.wide }]">
    <section class="paper rb-tbl" :aria-label="t('仓库目录')" @dragenter="dropEnter" @dragover="dropOver" @dragleave="dropLeave" @drop="dropDrop">
      <Transition name="dpd">
        <div v-if="repo.dropping" class="rb-drop" style="inset: 4px" aria-hidden="true">
          <div class="card">
            <div class="ic-box"><FolderInput /></div>
            <h3>{{ past ? t('在看过去的版本，不能导入') : t('导入到 {name}', { name: repo.dir ? nameOf(repo.dir) : t('根目录') }) }}</h3>
            <p>{{ past ? t('回到最新后再把文件夹拖进来。') : t('松开后先预览要导入的内容，确认后才会提交。') }}</p>
          </div>
        </div>
      </Transition>
      <div class="rb-tb">
        <template v-if="repo.multi.length > 1">
          <div class="rb-ctx">
            <span>{{ t("已选 {n} 项", { n: repo.multi.length }) }}</span>
            <span class="ws-sp" />
            <Btn variant="ghost" size="xs" :disabled="past" @click="repo.dlg = { kind: 'move', paths: [...repo.multi], dest: null, copy: false }"><FolderInput class="ic sm" />{{ t("移动到…") }}</Btn>
            <Btn variant="ghost" size="xs" @click="repo.dlg = { kind: 'move', paths: [...repo.multi], dest: null, copy: true }"><CopyPlus class="ic sm" />{{ t("复制到…") }}</Btn>
            <Btn variant="ghost" size="xs" :disabled="past" @click="repo.dlg = { kind: 'delete', paths: [...repo.multi] }"><Trash2 class="ic sm" />{{ t("删除…") }}</Btn>
            <Btn variant="ghost" size="xs" icon :aria-label="t('取消多选')" @click="repo.clearMulti()"><X /></Btn>
          </div>
        </template>
        <template v-else>
          <Btn variant="out" size="sm" :aria-disabled="past" :title="past ? pastTip() : t('在这一层新建目录')" @click="!past && mkHere()"><FolderPlus class="ic sm" /><span class="rb-wl">{{ t("新建目录") }}</span></Btn>
          <Btn variant="out" size="sm" :aria-disabled="past" :title="past ? pastTip() : t('把本地文件夹导入这一层')" @click="importTo(repo.dir)"><FolderInput class="ic sm" /><span class="rb-wl">{{ t("导入…") }}</span></Btn>
          <span class="sp" />
          <span class="found">{{ filtering ? t("找到 {n} 项", { n: repo.foundCount }) : subtitle }}</span>
          <Btn variant="out" size="sm" :title="t('导出这一层')" @click="exportAt(repo.sel !== null && repo.selected ? repo.sel : repo.dir, repo.selected?.kind === 'file')"><FileDown class="ic sm" /><span class="rb-wl">{{ t("导出…") }}</span></Btn>
          <Btn variant="ton" size="sm" :title="t('检出')" @click="repo.openCheckout()"><FolderDown class="ic sm" /><span class="rb-wl">{{ t("检出…") }}</span></Btn>
        </template>
      </div>
      <div v-if="past" class="rb-past">
        <History />
        <span>{{ t("在看 r{rev}（{day}）的样子。可以检出、导出，或从这个版本复制出分支；不能新建、改名、移动或删除。", { rev: repo.rev ?? "", day: repo.pastDay }) }}</span>
        <Btn variant="ghost" size="xs" @click="repo.backToLatest()">{{ t("回到最新") }}</Btn>
      </div>
      <div class="rb-th" role="row">
        <div class="c">{{ t("名称") }}</div>
        <div class="c rt">{{ t("版本", { ctx: "rev" }) }}</div>
        <div class="c">{{ t("作者") }}</div>
        <div class="c">{{ t("最后修改") }}</div>
        <div class="c rt sz">{{ t("大小") }}</div>
        <div class="c lk">{{ t("锁定") }}</div>
      </div>
      <div v-if="repo.dirs[repo.dir]?.refreshing" class="rb-thin"><i /></div>

      <div v-if="dirErr" class="rb-scroll">
        <ErrorState
          class="rb-err"
          :title="dirErr.kind === 'authz_denied' ? t('没有权限读这个目录') : dirErr.kind === 'not_found' ? t('这个地址不存在') : t('没能读取这个目录')"
          :desc="dirDesc"
          :detail="dirErr.kind === 'authz_denied' ? dirErr.message : undefined"
        >
          <Btn v-if="dirErr.kind === 'authz_denied'" variant="out" size="sm" @click="repo.switchAccount()">{{ t("换个账号登录") }}</Btn>
          <Btn variant="primary" size="sm" @click="repo.retryRoot()">{{ t("重试") }}</Btn>
        </ErrorState>
      </div>
      <div
        v-else
        ref="scroller"
        :class="['rb-scroll', { 'slide-in': repo.slide === 'in', 'slide-back': repo.slide === 'back' }]"
        tabindex="0"
        role="tree"
        :aria-label="t('目录')"
        aria-multiselectable="true"
        @scroll.passive="measure"
        @keydown="onKey"
        @contextmenu="blankMenu"
        @click.self="repo.select(null)"
      >
        <div class="rb-vh" :style="{ height: `${total}px` }" @click.self="repo.select(null)">
          <template v-if="repo.first">
            <div v-for="i in 9" :key="i" class="rb-r sk-row" :style="{ top: `${(i - 1) * ROW}px` }">
              <div class="c nm" style="padding-left: 30px"><Skeleton shape="sq" :w="16" :h="16" /><Skeleton :w="[120, 84, 150, 96, 110, 70, 132, 90, 104][i - 1]" :h="11" /></div>
              <div class="c rt"><Skeleton :w="34" :h="9" class="soft" /></div>
              <div class="c"><Skeleton :w="46" :h="9" class="soft" /></div>
              <div class="c"><Skeleton :w="52" :h="9" class="soft" /></div>
              <div class="c rt sz"><Skeleton :w="30" :h="9" class="soft" /></div>
              <div class="c lk" />
            </div>
          </template>
          <template v-for="{ r, i } in slice" :key="r.key">
            <div
              v-if="r.t === 'item'"
              :class="[
                'rb-r',
                {
                  zz: i % 2 === 1 && false,
                  sel: repo.sel === r.path && repo.multi.length < 2,
                  multi: repo.multi.includes(r.path),
                  open: r.open,
                  hi: repo.hi === r.path,
                  in: r.path in repo.fresh,
                  'drag-src': drag?.moved && drag.paths.includes(r.path),
                  'drop-t': drag?.moved && drag.over === r.path,
                  'past-only': r.gone,
                  'ql-on': extras.ql.mark === r.path,
                },
              ]"
              :style="{ top: `${i * ROW}px`, '--i': repo.fresh[r.path] ?? 0 }"
              role="treeitem"
              :aria-level="r.depth + 1"
              :aria-expanded="r.e.kind === 'dir' ? r.open : undefined"
              :aria-selected="isSel(r.path)"
              :data-drop="r.e.kind === 'dir' ? r.path : undefined"
              :title="r.path"
              @click="rowClick($event, r)"
              @dblclick="rowDbl(r)"
              @contextmenu="rowMenu($event, r)"
              @pointerdown="rowDown($event, r)"
            >
              <div class="c nm" :style="{ paddingLeft: `${filtering ? 10 : 6 + r.depth * 16}px` }">
                <span v-if="r.e.kind === 'dir'" class="tw" role="button" tabindex="-1" :aria-label="r.open ? t('收起') : t('展开')" @click.stop="repo.toggle(r.path)" @dblclick.stop><ChevronRight /></span>
                <span v-else class="tw none" />
                <component :is="r.e.kind === 'dir' ? (r.open ? FolderOpen : Folder) : fileIcon(r.e.name)" :class="['fi', r.e.kind]" />
                <span class="n">{{ r.e.name }}</span>
                <Lock v-if="r.e.lock" class="mk lkmin" />
                <span v-if="r.gone" class="tag sm">{{ t("最新版本里已删除") }}</span>
              </div>
              <div class="c rt rv">r{{ r.e.rev }}</div>
              <div class="c">{{ r.e.author }}</div>
              <div class="c">{{ fmtWhen(r.e.date, true) }}</div>
              <div class="c rt sz">{{ r.e.kind === "file" ? fmtSize(r.e.size) : "—" }}</div>
              <div class="c lk"><span v-if="r.e.lock" class="lkc" :title="t('{who} 锁定', { who: lockText(r.e) })"><Lock />{{ lockText(r.e) }}</span></div>
            </div>
            <div v-else-if="r.t === 'sk'" class="rb-r sk-row" :style="{ top: `${i * ROW}px` }">
              <div class="c nm" :style="{ paddingLeft: `${6 + r.depth * 16 + 22}px` }"><Skeleton :w="r.w" :h="11" /></div>
            </div>
            <div v-else-if="r.t === 'empty'" class="rb-r empty-row sk-row" :style="{ top: `${i * ROW}px` }">
              <div class="c nm" :style="{ paddingLeft: `${6 + r.depth * 16 + 22}px` }">{{ repo.dirs[parentOf(r.key.slice(3))]?.phase === "error" || repo.dirs[r.key.slice(3)]?.phase === "error" ? t('读取失败') : t('空目录') }}</div>
            </div>
            <div v-else :class="['rb-r', 'edit', 'new']" :style="{ top: `${i * ROW}px` }">
              <div class="c nm" :style="{ paddingLeft: `${6 + r.depth * 16}px` }">
                <span class="tw none" />
                <component :is="r.kind === 'mkdir' || r.e?.kind === 'dir' ? Folder : fileIcon(r.e?.name ?? '')" class="fi dir" />
                <input
                  v-if="repo.edit"
                  :ref="focusEdit"
                  v-model="repo.edit.val"
                  :class="['rb-ed', { err: !!repo.edit.err }]"
                  type="text"
                  spellcheck="false"
                  :aria-label="r.kind === 'mkdir' ? t('新目录名称') : t('新名称')"
                  :disabled="repo.edit.busy"
                  @keydown="edKey"
                  @blur="repo.edit && !repo.cmt && !repo.edit.busy && repo.cancelEdit()"
                />
                <div v-if="repo.edit?.err" class="ed-err"><CircleAlert />{{ repo.edit.err }}</div>
              </div>
              <div class="hint"><kbd>Enter</kbd>{{ t("写提交说明") }}<kbd>Esc</kbd>{{ t("取消") }}</div>
            </div>
          </template>
        </div>
        <div v-if="placeholder && !repo.edit" class="rb-empty">
          <div>
            <div class="ic-box"><FolderTree /></div>
            <h3>{{ filtering ? t('没有找到') : t('这是个空目录') }}</h3>
            <p>{{ filtering ? t('这一层没有名字里带「{q}」的项。', { q: repo.q }) : past ? t('在这个版本里，这一层没有内容。') : t('可以在这里新建目录，或者把本地文件夹导入进来。') }}</p>
            <div v-if="!filtering && !past" style="display: flex; gap: 8px; justify-content: center; margin-top: 14px">
              <Btn variant="out" size="sm" @click="repo.startMkdir()"><FolderPlus class="ic sm" />{{ t("新建目录") }}</Btn>
              <Btn variant="out" size="sm" @click="importTo(repo.dir)"><FolderInput class="ic sm" />{{ t("导入…") }}</Btn>
            </div>
          </div>
        </div>
      </div>
    </section>
    <RepoInspector @menu="inspMenu" />
  </div>

  <Teleport to="body">
    <div v-if="repo.cmt" class="cmt-pop menu-pop" :style="{ left: `${cmtPos.x}px`, top: `${cmtPos.y}px` }" role="dialog" :aria-label="t('提交说明')">
      <div class="what">
        <Upload />
        <div><b>{{ repo.cmt.what }}</b><span class="mono">{{ repo.cmt.detail }}</span></div>
      </div>
      <label for="rb-cmt">{{ t("提交说明") }}</label>
      <textarea id="rb-cmt" v-model="repo.cmt.msg" spellcheck="false" @keydown="cmtKey" />
      <div :class="['fh', { err: !!repo.cmt.err }]">{{ repo.cmt.err || (repo.head ? t('直接提交到服务器，会产生新版本 r{rev}。工作副本更新后才看得到。', { rev: repo.head + 1 }) : t('直接提交到服务器，会产生新版本。工作副本更新后才看得到。')) }}</div>
      <div class="ft">
        <Btn variant="out" size="sm" @click="repo.cmt = null">{{ t("取消") }}</Btn>
        <Btn variant="primary" size="sm" :loading="repo.cmt.busy" @click="repo.commitEdit()">{{ t("提交") }}</Btn>
      </div>
    </div>
    <div v-if="drag?.moved" class="rb-ghost" :style="{ left: `${drag.x}px`, top: `${drag.y}px` }">
      <span v-if="drag.copy" class="plus"><Copy /></span>
      <component :is="drag.icon" />
      {{ drag.label }}
      <span v-if="drag.over !== null" class="k">{{ drag.copy ? t('复制到') : t('移动到') }} {{ drag.over ? nameOf(drag.over) : t('根目录') }}</span>
    </div>
  </Teleport>
  <FilesMenu v-if="menu" :x="menu.x" :y="menu.y" :items="menuItems" @close="menu = null" />
</template>
