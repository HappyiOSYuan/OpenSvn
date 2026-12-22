<script setup lang="ts">
import SvSkeleton from "../components/server/SvSkeleton.vue";
import { Copy, Database, Download, Ellipsis, FolderOpen, Trash2 } from "lucide-vue-next";
import { computed, onBeforeUnmount, onMounted, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { revealInFolder } from "../api/bridge";
import NodeDown from "../components/server/NodeDown.vue";
import PopMenu from "../components/server/PopMenu.vue";
import RepoAcl from "../components/server/RepoAcl.vue";
import RepoBackup from "../components/server/RepoBackup.vue";
import RepoHook from "../components/server/RepoHook.vue";
import RepoInfo from "../components/server/RepoInfo.vue";
import Btn from "../components/ui/Btn.vue";
import Seg from "../components/ui/Seg.vue";
import { useServerStore, type RepoTab } from "../stores/server";
import { useDumpStore } from "../stores/dump";
import { platformName } from "../platform";
import { copyText } from "../utils/clipboard";

const sv = useServerStore();
const dumps = useDumpStore();
const route = useRoute();
const router = useRouter();
const name = computed(() => String(route.params.name));
const url = computed(() => sv.repoUrls?.lan[0] ?? sv.repoUrls?.local ?? "");
const TABS: { value: RepoTab; label: string }[] = [
  { value: "info", label: "概况" },
  { value: "acl", label: "用户与权限" },
  { value: "hook", label: "钩子" },
  { value: "bak", label: "备份" },
];
const finder = computed(() => (platformName.value === "windows" ? "资源管理器" : "访达"));

const nodeParam = computed(() => String(route.params.node));
async function enter() {
  await sv.useNode(nodeParam.value);
  if (nodeParam.value !== sv.nodeId || !sv.repos.some((r) => r.name === name.value)) {
    void router.replace(`/server/${encodeURIComponent(sv.nodeId)}`);
    return;
  }
  await sv.openRepo(name.value);
  void sv.loadUsers();
  void sv.loadAuthz();
  void sv.listenSchedule();
  loadTab(sv.tab);
}
function loadTab(t: RepoTab) {
  if (t === "hook") void sv.loadHook();
  if (t === "bak") void sv.loadBackups();
}
onMounted(enter);
watch([name, nodeParam], enter);
watch(() => sv.tab, loadTab);

function onKey(e: KeyboardEvent) {
  if (e.key !== "Tab" || !e.ctrlKey) return;
  e.preventDefault();
  const i = TABS.findIndex((t) => t.value === sv.tab);
  sv.tab = TABS[(i + (e.shiftKey ? -1 : 1) + TABS.length) % TABS.length].value;
}
function onFocus() {
  if (route.path.startsWith("/server") && sv.loaded) void sv.refreshCurrent();
}
onMounted(() => {
  window.addEventListener("keydown", onKey);
  window.addEventListener("focus", onFocus);
});
onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("focus", onFocus);
});

const moreItems = computed(() => [
  { key: "copy", label: "复制地址", icon: Copy },
  sv.isRemote ? { key: "reveal", label: "复制服务器上的路径", icon: Copy } : { key: "reveal", label: `在${finder.value}中显示`, icon: FolderOpen },
  { key: "export", label: "导出仓库…", icon: Download },
  { type: "sep" as const },
  { key: "del", label: "删除仓库…", icon: Trash2, red: true },
]);
function onMore(k: string) {
  if (k === "copy") void copyText(url.value);
  else if (k === "reveal" && sv.repoInfo) void (sv.isRemote ? copyText(sv.repoInfo.path) : revealInFolder(sv.repoInfo.path));
  else if (k === "export") dumps.dlg = { kind: "export", node: sv.nodeId, repo: name.value };
  else if (k === "del") sv.dlg = { kind: "delRepo" };
}
</script>

<template>
  <div class="bar">
    <span class="crumb" @click="router.push(`/server/${encodeURIComponent(sv.nodeId)}`)">{{ sv.node?.name ?? "这台电脑" }}</span><span class="crumb-sep">/</span>
    <span class="tile-s"><Database /></span>
    <h1 class="mono" style="font-size: 16px">{{ name }}</h1>
    <span class="sub ell hide-min">{{ url }}</span>
    <span class="sp" />
    <Seg v-model="sv.tab" :options="TABS" />
    <PopMenu :items="moreItems" align="right" :width="230" @pick="onMore">
      <template #default="{ toggle, open }"><Btn variant="glass" icon title="更多" aria-label="更多" :on="open" @click="toggle"><Ellipsis class="ic" /></Btn></template>
    </PopMenu>
  </div>
  <NodeDown v-if="sv.isRemote && sv.loaded && sv.nodeConn === 'down'" />
  <div v-else-if="!sv.repoInfo && sv.tab === 'info'" class="sv-scroll" aria-label="正在读取仓库"><SvSkeleton kind="repo" /></div>
  <div v-else-if="!sv.repoInfo && sv.tab === 'acl'" class="sv-tab" style="padding-bottom: 8px" aria-label="正在读取仓库"><RepoAcl /></div>
  <div v-else-if="!sv.repoInfo && sv.tab === 'hook'" class="sv-tab" style="padding-bottom: 8px" aria-label="正在读取仓库"><RepoHook /></div>
  <div v-else-if="!sv.repoInfo" class="sv-tab" style="padding-bottom: 8px" aria-label="正在读取仓库"><RepoBackup /></div>
  <div v-else-if="sv.tab === 'info'" class="sv-scroll"><RepoInfo /></div>
  <div v-else-if="sv.tab === 'acl'" class="sv-tab" style="padding-bottom: 8px"><RepoAcl /></div>
  <div v-else-if="sv.tab === 'hook'" class="sv-tab" style="padding-bottom: 8px"><RepoHook /></div>
  <div v-else class="sv-tab" style="padding-bottom: 8px"><RepoBackup /></div>
</template>
