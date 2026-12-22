<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, watch, watchEffect } from "vue";
import { useRoute, useRouter } from "vue-router";
import DialogHost from "./components/dialogs/DialogHost.vue";
import SideBar from "./components/layout/SideBar.vue";
import StatusPod from "./components/layout/StatusPod.vue";
import QuitTasks from "./components/layout/QuitTasks.vue";
import TransferPanel from "./components/transfer/TransferPanel.vue";
import { useTransferStore } from "./stores/transfer";
import UpdatePanel from "./components/updater/UpdatePanel.vue";
import IncomingToastStack from "./components/notify/IncomingToastStack.vue";
import { useIncomingStore } from "./stores/incoming";
import { useUpdatePrompt } from "./composables/useUpdatePrompt";
import UpfHost from "./components/preflight/UpfHost.vue";
import QuickLookPanel from "./components/quicklook/QuickLookPanel.vue";
import { usePodStore } from "./stores/pod";
import { useSettingsStore } from "./stores/settings";
import { useTmStore } from "./stores/timemachine";
import { useRepoStore } from "./stores/repo";
import { useWorkspaceStore } from "./stores/workspace";
import { useUiStore } from "./stores/ui";
import { useNarrow } from "./composables/useNarrow";
import { setSidebarRail } from "./api/bridge";

const route = useRoute();
const router = useRouter();
const tm = useTmStore();
const ws = useWorkspaceStore();
const settings = useSettingsStore();
const pod = usePodStore();
const repoStore = useRepoStore();
const transfer = useTransferStore();
useUpdatePrompt();
const incoming = useIncomingStore();
onMounted(() => void incoming.init(router));
onMounted(() => void transfer.listen());
onBeforeUnmount(() => transfer.stopListening());

const bare = computed(() => route.meta.bare === true);
/** Pages that are not redesigned yet sit inside one paper panel; redesigned routes set meta.legacy = false and draw their own panels. */
const legacy = computed(() => route.meta.legacy !== false && !bare.value);
const mock = import.meta.env.MODE === "mock";

// Below 1100px pages use their compact layout (.app.small). The sidebar is an icon rail then,
// and also when the user collapsed it (.app.side-rail), which leaves the page layout alone.
const narrow = useNarrow();
const ui = useUiStore();
const rail = computed(() => narrow.value || ui.sidebarCollapsed);
watch(() => ui.sidebarCollapsed, (c) => setSidebarRail(c), { immediate: true });

// ⌘\ / Ctrl+\：收起、展开侧栏
function onSideKey(e: KeyboardEvent) {
  if (bare.value || !(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey || e.code !== "Backslash") return;
  e.preventDefault();
  if (!narrow.value) ui.toggleSidebar();
}
onMounted(() => window.addEventListener("keydown", onSideKey));
onBeforeUnmount(() => window.removeEventListener("keydown", onSideKey));

// ⌘1 / ⌘2（Ctrl+1 / Ctrl+2）：工作副本 / 服务端
function onModeKey(e: KeyboardEvent) {
  if (bare.value || !(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey || (e.key !== "1" && e.key !== "2")) return;
  e.preventDefault();
  const wantServer = e.key === "2";
  if (wantServer === inServer.value) return;
  void router.push(wantServer ? "/server" : ws.list.length ? "/workspace" : "/welcome");
}
onMounted(() => window.addEventListener("keydown", onModeKey));
onBeforeUnmount(() => window.removeEventListener("keydown", onModeKey));

// 工作副本色相：设在窗口根上，切换时 --h / --sc 做 300ms 过渡（tokens.css）。欢迎页和向导没有工作副本，用 258。
const withWc = computed(() => !bare.value && route.name !== "welcome" && !!ws.currentPath);
// 服务端模式：整块光场换成节点色相（本机青绿 176）
const inServer = computed(() => String(route.name ?? "").startsWith("server"));
watchEffect(() => {
  const onRepo = route.name === "repo";
  const { h, sc } = onRepo ? repoStore.hue : inServer.value ? { h: String(route.params.node ?? "").startsWith("ssh-") ? 330 : 176, sc: 1 } : withWc.value ? settings.hueOf(ws.currentPath) : { h: 258, sc: 1 };
  const root = document.documentElement.style;
  root.setProperty("--h", String(h));
  root.setProperty("--sc", String(sc));
});
// 过去时（预览快照）：整个窗口褪色
watchEffect(() => document.documentElement.style.setProperty("--sat", pod.isPast ? "0" : "1"));

// 时光机抽屉只在工作区页里：从别的页面（冲突页的「时光机」按钮、「查看快照」）打开时先回到工作区
watch(
  () => tm.open,
  (o) => {
    if (o && route.name !== "workspace") void router.push({ name: "workspace" });
  },
);

// 光场三团光只在换屏时漂移（transform，GPU 合成）
const DRIFT: Record<string, [number, number][]> = {
  workspace: [[0, 0], [0, 0], [0, 0]],
  commit: [[760, 60], [-40, -30], [-120, 40]],
  history: [[180, 330], [0, -60], [160, -80]],
  conflict: [[420, 120], [-280, 0], [60, 40]],
  log: [[520, 260], [-220, -40], [40, -100]],
  settings: [[260, -40], [-200, -120], [0, 0]],
  repo: [[140, 210], [-60, -40], [100, 60]],
  server: [[300, -60], [-120, -40], [80, 40]],
  "server-repo": [[620, 40], [-60, -90], [-80, 60]],
  welcome: [[420, 260], [-160, -60], [-200, -120]],
  setup: [[380, 240], [-120, -40], [-160, -100]],
};
const blob = (i: number) => {
  const [x, y] = (DRIFT[String(route.name)] ?? DRIFT.workspace)[i];
  return { transform: `translate(${x}px, ${y}px)` };
};
</script>

<template>
  <div :class="['app', { mock, small: narrow, 'side-rail': rail, bare }]">
    <div class="lightfield" aria-hidden="true"><i :style="blob(0)" /><i :style="blob(1)" /><i :style="blob(2)" /></div>
    <div class="win-drag" />
    <SideBar v-if="!bare" :narrow="narrow" />
    <div class="main-wrap">
      <main :key="String(route.name)" :class="['page', { canvas: legacy }]">
        <router-view />
      </main>
      <StatusPod v-if="!bare" />
      <TransferPanel v-if="!bare" />
    </div>
    <DialogHost />
    <QuitTasks />
    <QuickLookPanel />
    <UpfHost />
    <IncomingToastStack v-if="!bare" />
    <UpdatePanel v-if="!bare" />
  </div>
</template>
