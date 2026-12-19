<script setup lang="ts">
import { GitMerge } from "lucide-vue-next";
import { computed, onMounted, ref, watch } from "vue";
import ConflictPanel from "../components/conflict/ConflictPanel.vue";
import PageTop from "../components/layout/PageTop.vue";
import EmptyState from "../components/ui/EmptyState.vue";
import { useWcStore } from "../stores/wc";
import { useWorkspaceStore } from "../stores/workspace";
import { useWsViewStore } from "../stores/wsView";
import { categoryOf, splitPath } from "../utils/wc";

// 占位：「冲突」视图的完整改版在后面的任务里做。这里只把现有的冲突解决组件放进新外壳的路由里。
const ws = useWorkspaceStore();
const wc = useWcStore();
const view = useWsViewStore();

const path = computed(() => ws.currentPath ?? "");
const files = computed(() =>
  (wc.snap(path.value)?.items ?? [])
    .filter((s) => categoryOf(s) === "conflict")
    .map((s) => ({ s, ...splitPath(s.path) })),
);
const sel = ref<string | null>(null);
const focus = computed(() => files.value.find((f) => f.s.path === sel.value) ?? files.value[0] ?? null);
watch(files, () => {
  if (!files.value.some((f) => f.s.path === sel.value)) sel.value = files.value[0]?.s.path ?? null;
});
onMounted(() => {
  if (path.value && !wc.snap(path.value)) void wc.refresh(path.value);
});
</script>

<template>
  <PageTop title="解决冲突" :sub="files.length ? `${files.length} 个文件` : ''" />
  <div v-if="files.length" class="cf-page">
    <div class="cf-page-list">
      <button v-for="f in files" :key="f.s.path" type="button" :class="['cf-page-row', { on: focus?.s.path === f.s.path }]" @click="sel = f.s.path">
        <span class="badge C">C</span><span class="cf-page-name trunc">{{ f.name }}</span>
      </button>
    </div>
    <div class="dwrap cf-page-body">
      <ConflictPanel v-if="focus" :path="path" :file="focus.s.path" :name="focus.name" :dir="focus.dir" :stat="wc.snap(path)?.stats[focus.s.path] ?? null" :stamp="view.stamp" />
    </div>
  </div>
  <EmptyState v-else title="没有冲突" desc="更新后如果服务器的改动和本地改动落在同一处，冲突文件会出现在这里。" tone="ok">
    <template #icon><GitMerge /></template>
  </EmptyState>
</template>

<style>
.cf-page { flex: 1; min-height: 0; display: flex; }
.cf-page-list { width: 220px; flex: none; border-right: 1px solid var(--line); overflow-y: auto; padding: 8px 6px; display: flex; flex-direction: column; gap: 2px; }
.cf-page-row { display: flex; align-items: center; gap: 8px; height: 32px; padding: 0 8px; border: 0; border-radius: 8px; background: transparent; text-align: left; font-size: 13px; }
.cf-page-row:hover { background: var(--state); }
.cf-page-row.on { background: var(--sel); }
.cf-page-name { min-width: 0; }
.cf-page-body { flex: 1; min-width: 0; }
</style>
