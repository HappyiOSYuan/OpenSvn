<script setup lang="ts">
import {
  ArrowDownToLine,
  Download,
  FileDiff,
  FolderOpen,
  GitCommitHorizontal,
  History,
  Moon,
  Plus,
  Settings,
  Sun,
  TriangleAlert,
} from "lucide-vue-next";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import appIcon from "../../assets/app-icon.png";
import ConfirmDialog from "../ui/ConfirmDialog.vue";
import { openWorkspaceDialog } from "../../actions";
import { useConflictStore } from "../../stores/conflict";
import { useSettingsStore } from "../../stores/settings";
import { useUiStore } from "../../stores/ui";
import { useWorkspaceStore } from "../../stores/workspace";

defineProps<{ rail: boolean }>();

const route = useRoute();
const router = useRouter();
const ws = useWorkspaceStore();
const ui = useUiStore();
const settings = useSettingsStore();

const hasWc = computed(() => ws.list.length > 0);
const dark = ref(document.documentElement.classList.contains("dark"));
const obs = new MutationObserver(() => (dark.value = document.documentElement.classList.contains("dark")));
obs.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
onBeforeUnmount(() => obs.disconnect());

const views = computed(() => [
  { name: "workspace", label: "工作区", icon: FileDiff, count: ws.currentMeta?.changed },
  { name: "commit", label: "提交", icon: GitCommitHorizontal, count: ws.currentMeta?.commitable },
  { name: "history", label: "历史", icon: History, count: undefined as number | undefined },
]);

function viewOn(name: string) {
  return route.name === name;
}

const cf = useConflictStore();
/** Leaving a working copy with unsaved conflict choices asks first. */
const leaving = ref<{ to: string; files: number } | null>(null);
function selectWc(path: string) {
  const from = ws.currentPath;
  const unsaved = from && from !== path ? cf.unsavedOf(from).length : 0;
  if (unsaved) {
    leaving.value = { to: path, files: unsaved };
    return;
  }
  go(path);
}
function confirmLeave() {
  const l = leaving.value;
  leaving.value = null;
  if (!l) return;
  if (ws.currentPath) cf.discard(ws.currentPath);
  go(l.to);
}
function go(path: string) {
  ws.select(path);
  if (!["workspace", "commit", "history"].includes(String(route.name))) void router.push("/workspace");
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
</script>

<template>
  <!-- 窄栏：窗口宽度 < 1100px -->
  <aside v-if="rail" class="side rail">
    <div class="side-drag" />
    <img class="app-icon-img" :src="appIcon" alt="OpenSvn" width="30" height="30" style="margin: 14px 0 10px; border-radius: 8px" />
    <div class="rail-group">
      <template v-for="v in views" :key="v.name">
        <button v-if="hasWc" type="button" :class="['rail-item', { on: viewOn(v.name) }]" :title="v.label" @click="router.push('/' + v.name)">
          <component :is="v.icon" :class="['ic', { inv: viewOn(v.name) }]" />
        </button>
        <div v-else class="rail-item dis" :title="v.label"><component :is="v.icon" class="ic" /></div>
      </template>
    </div>
    <div class="rail-sep" />
    <div class="rail-group">
      <button
        v-for="w in ws.list"
        :key="w.path"
        type="button"
        :class="['rail-wc', { on: w.path === ws.currentPath }]"
        :title="w.name"
        @click="selectWc(w.path)"
      >
        {{ w.name.slice(0, 1) }}<span v-if="ws.meta[w.path]?.conflicts" class="rail-dot" />
      </button>
      <button type="button" class="rail-item" title="添加或检出工作副本" @click.stop="menuOpen = !menuOpen">
        <Plus class="ic" />
      </button>
    </div>
    <div class="grow" />
    <button type="button" :class="['rail-item', { on: route.name === 'settings' }]" title="设置" @click="router.push('/settings')">
      <Settings :class="['ic', { inv: route.name === 'settings' }]" />
    </button>
    <div v-if="menuOpen" class="side-menu rail-menu" @click.stop>
      <button type="button" class="side-menu-item" @click="pickOpen"><FolderOpen class="ic sm" />打开工作副本</button>
      <button type="button" class="side-menu-item" @click="pickCheckout"><Download class="ic sm" />检出仓库</button>
    </div>
  </aside>

  <!-- 完整侧栏 -->
  <aside v-else class="side">
    <div class="side-drag" />
    <div class="brand">
      <img class="app-icon-img" :src="appIcon" alt="" width="30" height="30" style="border-radius: 8px" />
      <div><div class="brand-name">OpenSvn</div></div>
    </div>
    <div class="group-h">视图</div>
    <template v-for="v in views" :key="v.name">
      <button v-if="hasWc" type="button" :class="['nav', { on: viewOn(v.name) }]" @click="router.push('/' + v.name)">
        <component :is="v.icon" :class="['ic', { inv: viewOn(v.name) }]" /><span>{{ v.label }}</span>
        <span v-if="v.count" class="nav-n">{{ v.count }}</span>
      </button>
      <div v-else class="nav dis"><component :is="v.icon" class="ic" /><span>{{ v.label }}</span></div>
    </template>
    <div class="group-h row-between">
      <span>工作副本</span>
      <button type="button" class="group-plus" title="添加或检出工作副本" aria-label="添加或检出工作副本" @click.stop="menuOpen = !menuOpen">
        <Plus class="ic sm" />
      </button>
    </div>
    <div v-if="menuOpen" class="side-menu" @click.stop>
      <button type="button" class="side-menu-item" @click="pickOpen"><FolderOpen class="ic sm" />打开工作副本</button>
      <button type="button" class="side-menu-item" @click="pickCheckout"><Download class="ic sm" />检出仓库</button>
    </div>
    <div v-if="!hasWc" class="wc-empty">暂无工作副本</div>
    <button
      v-for="w in ws.list"
      :key="w.path"
      type="button"
      :class="['wc', { on: w.path === ws.currentPath }]"
      :title="w.path"
      @click="selectWc(w.path)"
    >
      <div class="wc-name trunc">{{ w.name }}</div>
      <div class="wc-meta">
        <span class="mono trunc">{{ w.branch ?? "" }}</span>
        <span class="wc-marks">
          <span v-if="ws.meta[w.path]?.conflicts" class="wc-mark red"><TriangleAlert class="ic tint-red" />冲突 {{ ws.meta[w.path].conflicts }}</span>
          <span v-if="ws.meta[w.path]?.incoming" class="wc-mark blue"><ArrowDownToLine class="ic tint-blue" />{{ ws.meta[w.path].incoming }}</span>
        </span>
      </div>
    </button>
    <div class="grow" />
    <div class="side-foot">
      <button type="button" :class="['foot-btn', { on: route.name === 'settings' }]" @click="router.push('/settings')">
        <Settings :class="['ic sm', { inv: route.name === 'settings' }]" />设置
      </button>
      <button type="button" class="foot-btn" :title="dark ? '切换为浅色' : '切换为深色'" @click="settings.toggleTheme()">
        <Moon v-if="dark" class="ic sm" /><Sun v-else class="ic sm" />主题
      </button>
    </div>
  </aside>
  <ConfirmDialog
    :open="leaving !== null"
    title="放弃未保存的选择？"
    :desc="leaving && leaving.files > 1 ? `切换工作副本会放弃 ${leaving.files} 个文件里未保存的冲突选择。` : '切换工作副本会放弃这个文件里未保存的冲突选择。'"
    :icon="TriangleAlert"
    confirm-label="放弃选择"
    @confirm="confirmLeave"
    @close="leaving = null"
  />
</template>
