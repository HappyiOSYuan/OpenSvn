<script setup lang="ts">
import {
  ArrowDownToLine,
  Bell,
  ChevronDown,
  Download,
  Files,
  FolderGit2,
  FolderOpen,
  GitBranch,
  GitMerge,
  History,
  Merge,
  PanelLeft,
  Pin,
  Plus,
  ScrollText,
  Server,
  Settings,
  Tag,
  Terminal,
  Copy,
  ListX,
  Trash2,
  Waypoints,
  TriangleAlert,
  Upload,
} from "lucide-vue-next";
import { computed, onMounted, ref, watch } from "vue";
import { appInfo, toCommandError } from "../../api/svn";
import type { WorkspaceEntry } from "../../api/types";
import { incomingTitle } from "../../utils/wc";
import { useRoute, useRouter } from "vue-router";
import Btn from "../ui/Btn.vue";
import ServerSide from "../server/ServerSide.vue";
import RepoSide from "../repo/RepoSide.vue";
import ConfirmDialog from "../ui/ConfirmDialog.vue";
import TrashWcDialog from "./TrashWcDialog.vue";
import UpdateRow from "../updater/UpdateRow.vue";
import { openWorkspaceDialog } from "../../actions";
import { openContextMenu } from "../../composables/useContextMenu";
import { revealInFolder } from "../../api/bridge";
import { platformName } from "../../platform";
import { fileManagerName, trashName } from "../../utils/conflict";
import { useRelocateStore } from "../../stores/relocate";
import { useTransferStore } from "../../stores/transfer";
import { useWcStore } from "../../stores/wc";
import { useAccessStore } from "../../stores/access";
import { useCmdlogStore } from "../../stores/cmdlog";
import { useExtrasStore } from "../../stores/extras";
import { useIncomingStore } from "../../stores/incoming";
import { useBranchStore } from "../../stores/branch";
import { useUptoStore } from "../../stores/upto";
import "../../styles/aftercommit.css";
import { useConflictStore } from "../../stores/conflict";
import { useMergeStore } from "../../stores/merge";
import { usePodStore } from "../../stores/pod";
import { useSettingsStore } from "../../stores/settings";
import { useSvnStore } from "../../stores/svn";
import { useUiStore } from "../../stores/ui";
import { useWorkspaceStore } from "../../stores/workspace";
import { t } from "../../i18n";

/**
 * 侧栏（handoff 3.1）：224 宽，960 下或手动收起时是 60 宽的图标条（由 .app.side-rail 的 CSS 完成，模板不变）。
 * 工作副本行：色块 + 名称 + 分支 + 徽标；当前的浮成卡，内嵌四个视图入口和计数，指示块在入口之间滑动。
 * 后台任务：色块外圈转，第二行写任务文字（来自状态舱 store 里属于该工作副本的进行中任务）。
 */
const props = defineProps<{ narrow?: boolean }>();

const route = useRoute();
const router = useRouter();
const ws = useWorkspaceStore();
const ui = useUiStore();
const pod = usePodStore();
const svn = useSvnStore();
const settings = useSettingsStore();
const br = useBranchStore();
const access = useAccessStore();
const upto = useUptoStore();
const mg = useMergeStore();
const cmdlog = useCmdlogStore();
const extras = useExtrasStore();
const incoming = useIncomingStore();
const relocate = useRelocateStore();
const transfers = useTransferStore();
const wcs = useWcStore();

/** Why this working copy cannot be taken away right now; empty when it can. */
function busyReason(path: string): string {
  const checkout = (ui.checkout.phase === "running" || ui.checkout.phase === "cancelling") && ui.checkout.dest === path;
  return checkout || wcs.updating?.path === path || transfers.isRunningIn(path) || pod.busyByPath[path] !== undefined ? t("这个工作副本上有操作正在进行") : "";
}
const trashing = ref<WorkspaceEntry | null>(null);
/** The one to show once `path` is gone: the next in the list, else the one before. */
function neighbourOf(path: string): string | null {
  const i = ws.list.findIndex((w) => w.path === path);
  return (ws.list[i + 1] ?? ws.list[i - 1])?.path ?? null;
}
/** After `path` left the list: keep the current one, else take its neighbour, else the welcome page. */
async function afterGone(path: string, wasCurrent: boolean, next: string | null) {
  wcs.forget(path);
  if (wasCurrent && next) ws.select(next);
  if (!ws.list.length && !inServer.value) await router.push("/welcome");
}
async function removeFromList(w: { path: string; name: string }) {
  const previous = ws.currentPath;
  const next = neighbourOf(w.path);
  try {
    await ws.remove(w.path);
  } catch (e) {
    pod.result({ wcPath: null, tone: "err", title: () => t("没能从列表移除 {name}", { name: w.name }), sub: toCommandError(e).message.split("\n")[0] });
    return;
  }
  // Before the pod: a change of view takes an undo away.
  await afterGone(w.path, previous === w.path, next);
  pod.undo({
    wcPath: null,
    title: () => t("已从列表移除 {name}", { name: w.name }),
    sub: () => t("电脑上的文件没有动"),
    seconds: 10,
    onUndo: () => void restore(w, previous),
  });
}
async function restore(w: { path: string; name: string }, previous: string | null) {
  try {
    await ws.add(w.path);
    ws.select(previous ?? w.path);
    if (route.name === "welcome") void router.push("/workspace");
  } catch (e) {
    pod.result({ wcPath: null, tone: "err", title: () => t("没能把 {name} 加回列表", { name: w.name }), sub: toCommandError(e).message.split("\n")[0] });
  }
}
async function onTrashed(path: string) {
  const name = trashing.value?.name ?? "";
  const wasCurrent = ws.currentPath === path;
  const next = neighbourOf(path);
  trashing.value = null;
  await ws.load();
  await afterGone(path, wasCurrent, next);
  pod.result({ wcPath: null, tone: "ok", ttl: 6000, title: () => t("已把 {name} 移到{trash}", { name, trash: trashName() }), sub: () => t("服务器上的仓库不受影响。") });
}

/** Right-click on a working copy card: terminal, folder, path, address, log, and taking it away. */
function wcMenu(e: MouseEvent, w: WorkspaceEntry) {
  openContextMenu(e, () => {
    const busy = busyReason(w.path);
    return [
    { label: w.name, head: true, run: () => undefined },
    { label: t("在终端中打开"), icon: Terminal, run: () => void extras.openInTerminal(w.path, w.path) },
    { label: t("在{app}中显示", { app: fileManagerName() }), icon: FolderOpen, run: () => void revealInFolder(w.path) },
    { label: t("复制路径"), icon: Copy, run: () => void navigator.clipboard.writeText(w.path) },
    { label: t("修改服务器地址…"), icon: Waypoints, disabled: !w.url || !!busy, sub: busy || undefined, run: () => relocate.open(w.path) },
    { label: t("新提交通知"), icon: Bell, sepBefore: true, sub: incoming.menuHint(w.path), checked: incoming.watches(w.path), run: () => void incoming.toggle(w.path, w.name) },
    { label: t("命令记录"), sub: t("只看这个工作副本"), icon: ScrollText, sepBefore: true, run: () => (cmdlog.openFor({ wc: w.path }), void router.push("/log")) },
    { label: t("从列表移除"), icon: ListX, sepBefore: true, disabled: !!busy, sub: busy || undefined, run: () => void removeFromList(w) },
    {
      label: t("移到{trash}…", { trash: trashName() }),
      icon: Trash2,
      danger: true,
      disabled: !!busy || !!w.missing,
      sub: busy || (w.missing ? t("文件夹已经不在了") : undefined),
      run: () => (trashing.value = w),
    },
    ];
  });
}

const hasWc = computed(() => ws.list.length > 0);

// 收起 / 展开按钮；窗口窄于 1100 时固定收起
const sideKey = computed(() => (platformName.value === "windows" ? "Ctrl+\\" : "⌘\\"));
const collapsed = computed(() => !!props.narrow || ui.sidebarCollapsed);
const toggleTitle = computed(() =>
  props.narrow ? t("窗口窄于 1100px 时侧栏保持收起，拉宽窗口后可展开") : ui.sidebarCollapsed ? t("展开侧栏（{key}）", { key: sideKey.value }) : t("收起侧栏（{key}）", { key: sideKey.value }),
);

// 顶部「工作副本 / 服务端」切换：切换整条侧栏和画布（⌘1 / ⌘2）
const inServer = computed(() => String(route.name ?? "").startsWith("server"));
function setMode(srv: boolean) {
  if (srv === inServer.value) return;
  void router.push(srv ? "/server" : hasWc.value ? "/workspace" : "/welcome");
}

// 每个工作副本的色相：列表一变就补分配（按列表顺序取候选环），存本地
watch(
  () => ws.list.map((w) => w.path).join("\n"),
  () => settings.ensureHues(ws.list),
  { immediate: true },
);
const hueStyle = (path: string) => {
  const { h, sc } = settings.hueOf(path);
  return { "--wh": String(h), "--wsc": String(sc) };
};

const VIEWS = [
  { name: "workspace", label: () => t("工作区"), icon: Files },
  { name: "commit", label: () => t("提交"), icon: Upload },
  { name: "history", label: () => t("历史"), icon: History },
  { name: "conflict", label: () => t("冲突"), icon: GitMerge },
] as const;
const viewIndex = computed(() => VIEWS.findIndex((v) => v.name === route.name));
function countOf(name: string, path: string): number | undefined {
  if (access.issueOf(path)) return undefined;
  const m = ws.meta[path];
  if (!m) return undefined;
  if (name === "workspace") return m.changed || undefined;
  if (name === "commit") return m.commitable || undefined;
  if (name === "conflict") return m.conflicts || undefined;
  return undefined;
}
function tileIcon(branch: string | null) {
  if (branch?.startsWith("tags")) return Tag;
  if (branch?.startsWith("branches")) return GitBranch;
  return FolderGit2;
}
const taskText = (path: string) => pod.busyByPath[path];

const cf = useConflictStore();
/** Leaving a working copy with unsaved conflict choices asks first. */
const leaving = ref<{ to: string; files: number; then?: () => void } | null>(null);
function selectWc(path: string, then?: () => void) {
  const from = ws.currentPath;
  const unsaved = from && from !== path ? cf.unsavedOf(from).length : 0;
  if (unsaved) {
    leaving.value = { to: path, files: unsaved, then };
    return;
  }
  go(path);
  then?.();
}
// 新提交通知的「查看」「更新」换工作副本时，走同一套询问。
incoming.useSwitcher(selectWc);
function confirmLeave() {
  const l = leaving.value;
  leaving.value = null;
  if (!l) return;
  if (ws.currentPath) cf.discard(ws.currentPath);
  go(l.to);
  l.then?.();
}
function go(path: string) {
  ws.select(path);
  if (!VIEWS.some((v) => v.name === route.name)) void router.push("/workspace");
}

// "+" menu
const menuOpen = ref(false);
function closeMenu() {
  menuOpen.value = false;
}
watch(menuOpen, (o) => {
  if (o) window.setTimeout(() => document.addEventListener("click", closeMenu, { once: true }), 0);
});
function pickOpen() {
  menuOpen.value = false;
  void openWorkspaceDialog(router);
}
function pickCheckout() {
  menuOpen.value = false;
  ui.openCheckout();
}

const checkingOut = computed(() => ui.checkout.phase === "running" || ui.checkout.phase === "cancelling");
const coName = computed(() => ui.checkout.dest.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || t("新的工作副本"));

const det = computed(() => svn.detection);
const envOk = computed(() => det.value?.kind === "found");
const appVer = ref("");
onMounted(async () => {
  try {
    appVer.value = (await appInfo()).version;
  } catch {
    /* no version line when the backend can't answer */
  }
});
const verPrefix = computed(() => (appVer.value ? `v${appVer.value} · ` : ""));
const envText = computed(() => (det.value?.kind === "found" ? `${verPrefix.value}svn ${det.value.version}` : `${verPrefix.value}${t("没有找到 svn")}`));
const envTitle = computed(() => {
  const head = appVer.value ? `OpenSvn ${appVer.value}\n` : "";
  return head + (det.value?.kind === "found" ? det.value.path : t("没有找到 svn"));
});
</script>

<template>
  <aside class="side" :aria-label="t('侧栏')">
    <div class="drag side-top">
      <!-- A disabled button gets no tooltip: the wrapper carries it. -->
      <span class="side-toggle-w" :title="toggleTitle">
        <button type="button" class="side-toggle" :disabled="narrow" :aria-label="toggleTitle" :aria-expanded="!collapsed" @click="ui.toggleSidebar()"><PanelLeft class="ic" /></button>
      </span>
    </div>
    <div :class="['mode-sw', { srv: inServer }]" role="tablist" :aria-label="t('工作副本或服务端')">
      <span class="knob" />
      <button type="button" role="tab" :class="{ on: !inServer }" :aria-selected="!inServer" :title="t('工作副本（⌘1）')" @click="setMode(false)"><FolderGit2 class="ic" /><span>{{ t("工作副本", { ctx: "tab" }) }}</span></button>
      <button type="button" role="tab" :class="{ on: inServer }" :aria-selected="inServer" :title="t('服务端（⌘2）')" @click="setMode(true)"><Server class="ic" /><span>{{ t("服务端") }}</span></button>
    </div>
    <ServerSide v-if="inServer" />
    <div v-else class="side-body side-sw-in back">
    <div class="side-h">
      <span>{{ t("工作副本", { ctx: "heading" }) }}</span>
      <Btn variant="ghost" size="sm" icon :title="t('添加或检出工作副本')" :aria-label="t('添加或检出工作副本')" :aria-expanded="menuOpen" @click.stop="menuOpen = !menuOpen"><Plus /></Btn>
      <Transition name="pop">
        <div v-if="menuOpen" class="menu-pop left" style="top: 32px; left: 8px" role="menu" @click.stop>
          <button type="button" class="side-menu-item" role="menuitem" @click="pickOpen"><FolderOpen class="ic" />{{ t("打开工作副本") }}</button>
          <button type="button" class="side-menu-item" role="menuitem" @click="pickCheckout"><Download class="ic" />{{ t("检出仓库") }}</button>
        </div>
      </Transition>
    </div>

    <div class="wcs">
      <div v-if="!hasWc && !checkingOut" class="side-empty">{{ t("暂无工作副本") }}</div>
      <div v-for="w in ws.list" :key="w.path" @contextmenu.prevent="wcMenu($event, w)" :class="['wc', { cur: w.path === ws.currentPath && route.name !== 'repo' && route.name !== 'log', lit: br.lit === w.path, 'ah-old': !!access.issueOf(w.path) }]" :style="hueStyle(w.path)">
        <button type="button" class="wc-row" :title="`${w.name}  ${w.branch ?? ''}`" :aria-current="w.path === ws.currentPath" @click="selectWc(w.path)">
          <span :class="['wc-tile', { busy: taskText(w.path) !== undefined }]"><component :is="tileIcon(w.branch)" class="ic" /><svg class="busy-ring" viewBox="0 0 32 32" aria-hidden="true"><rect class="trk" x="1" y="1" width="30" height="30" rx="10" /><rect class="arc" x="1" y="1" width="30" height="30" rx="10" pathLength="100" /></svg></span>
          <span class="wc-t">
            <div class="wc-n">{{ w.name }}</div>
            <div v-if="taskText(w.path)" class="wc-b task">{{ taskText(w.path) }}</div>
            <div v-else-if="access.issueOf(w.path)" class="wc-b ah-wst">{{ access.issueOf(w.path)?.kind === "new" ? t("需要更新的 svn") : t("需要升级") }}</div>
            <div v-else-if="w.path === ws.currentPath && w.branch" class="wc-b chip-line">
              <span
                :class="['wc-br', { 'open-pop': br.menu.open }]"
                role="button"
                tabindex="0"
                data-br-chip
                aria-haspopup="menu"
                :aria-expanded="br.menu.open"
                :aria-label="t('当前分支 {branch}，切换分支或标签', { branch: w.branch })"
                :title="t('切换分支或标签（⌘B）')"
                @click.stop="br.openMenu($event.currentTarget as Element)"
                @keydown.enter.stop.prevent="br.openMenu($event.currentTarget as Element)"
                @keydown.space.stop.prevent="br.openMenu($event.currentTarget as Element)"
              >
                <span class="bn"><Transition name="brroll"><span :key="w.branch">{{ w.branch }}</span></Transition></span>
                <ChevronDown />
              </span>
              <span v-if="upto.pinned[w.path]" class="wc-pin" :title="t('工作副本停在 r{rev}', { rev: upto.pinned[w.path] ?? '' })"><Pin class="ic" />r{{ upto.pinned[w.path] }}</span>
            </div>
            <div v-else class="wc-b">{{ w.branch ?? "" }}</div>
          </span>
          <span v-if="!access.issueOf(w.path)" class="wc-badges">
            <span v-if="mg.recordOf(w.path)" class="bdg mg" :aria-label="t('有一次合并还没提交')" :title="t('有一次合并还没提交')"><Merge class="ic" /></span>
            <span v-if="ws.meta[w.path]?.conflicts || pod.failedPaths.has(w.path)" class="bdg conf" :title="t('{n} 个冲突', { n: ws.meta[w.path]?.conflicts ?? 0 })">
              <GitMerge v-if="ws.meta[w.path]?.conflicts" class="ic" /><TriangleAlert v-else class="ic" />{{ ws.meta[w.path]?.conflicts || "" }}
            </span>
            <span v-if="ws.meta[w.path]?.incoming && taskText(w.path) === undefined" class="bdg inc" :title="incomingTitle(ws.meta[w.path].incoming, ws.meta[w.path].incomingFiles)">
              <ArrowDownToLine class="ic" />{{ ws.meta[w.path].incomingFiles || ws.meta[w.path].incoming }}
            </span>
          </span>
          <span v-if="ws.meta[w.path]?.conflicts && !access.issueOf(w.path)" class="pip" />
        </button>
        <div class="wc-nav">
          <div>
            <span class="nv-ind" :style="{ transform: `translateY(${Math.max(viewIndex, 0) * 32}px)`, opacity: w.path === ws.currentPath && viewIndex >= 0 ? 1 : 0 }" />
            <button
              v-for="v in VIEWS"
              :key="v.name"
              type="button"
              :class="['nv', { on: w.path === ws.currentPath && route.name === v.name }]"
              :title="v.label()"
              :tabindex="w.path === ws.currentPath ? 0 : -1"
              @click="router.push('/' + v.name)"
            >
              <component :is="v.icon" class="ic" /><span>{{ v.label() }}</span>
              <span v-if="countOf(v.name, w.path)" :class="['ct', { red: v.name === 'conflict' }]">{{ countOf(v.name, w.path) }}</span>
            </button>
          </div>
        </div>
      </div>
      <!-- 检出进行中：侧栏先出现一张临时卡 -->
      <div v-if="checkingOut" class="wc" style="--wh: 258; --wsc: 1">
        <div class="wc-row" :title="t('正在检出 {name}', { name: coName })">
          <span class="wc-tile busy"><Download class="ic" /><svg class="busy-ring" viewBox="0 0 32 32" aria-hidden="true"><rect class="trk" x="1" y="1" width="30" height="30" rx="10" /><rect class="arc" x="1" y="1" width="30" height="30" rx="10" pathLength="100" /></svg></span>
          <span class="wc-t">
            <div class="wc-n">{{ coName }}</div>
            <div class="wc-b task">{{ ui.checkout.phase === "cancelling" ? t("正在取消…") : t("正在检出…") }}</div>
          </span>
        </div>
      </div>
      <RepoSide />
    </div>
    </div>

    <div class="side-f">
      <button type="button" :class="['nv', { on: route.name === 'settings' }]" :title="t('设置')" @click="router.push('/settings')">
        <Settings class="ic" /><span>{{ t("设置") }}</span>
      </button>
      <UpdateRow />
      <button type="button" :class="['env', 'env-b', { on: route.name === 'log' }]" :title="t('命令记录：OpenSvn 运行过的 svn 命令（{env}）', { env: envTitle })" @click="cmdlog.openFor()">
        <i :class="['dot', { bad: !envOk }]" /><span>{{ envText }}</span><span class="env-r"><ScrollText class="ic" /><span>{{ t("命令记录") }}</span></span>
      </button>
    </div>
    <TrashWcDialog :wc="trashing" :busy-reason="trashing ? busyReason(trashing.path) : ''" @close="trashing = null" @trashed="onTrashed" />
  </aside>
  <ConfirmDialog
    :open="leaving !== null"
    :title="t('放弃未保存的选择？')"
    :desc="leaving && leaving.files > 1 ? t('切换工作副本会放弃 {n} 个文件里未保存的冲突选择。', { n: leaving.files }) : t('切换工作副本会放弃这个文件里未保存的冲突选择。')"
    :icon="TriangleAlert"
    :confirm-label="t('放弃选择')"
    @confirm="confirmLeave"
    @close="leaving = null"
  />
</template>
