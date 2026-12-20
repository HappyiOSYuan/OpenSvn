<script setup lang="ts">
import { DatabaseZap, LoaderCircle } from "lucide-vue-next";
import { computed } from "vue";
import { useAccessStore } from "../../stores/access";
import { useWorkspaceStore } from "../../stores/workspace";
import { mb } from "../../utils/access";
import Btn from "../ui/Btn.vue";
import ProgressBar from "../ui/ProgressBar.vue";

/** 没缓存时的提示卡与缓存进度卡（handoff 5.4）：搜索要从服务器逐条取历史，所以慢。 */
const props = defineProps<{ path: string; headRev: number | null }>();
const access = useAccessStore();
const ws = useWorkspaceStore();
const name = computed(() => ws.list.find((w) => w.path === props.path)?.name ?? "");
const running = computed(() => !!access.cacheRunning[props.path]);
const prog = computed(() => access.cacheProgress[props.path]);
const pct = computed(() => (prog.value?.total ? Math.round((prog.value.done / prog.value.total) * 100) : null));
const size = computed(() => mb(Math.max(1, props.headRev ?? 1) * 2200));
</script>

<template>
  <div v-if="running" class="ah-offer busy" role="status">
    <LoaderCircle class="spin" />
    <div>
      <div class="t">正在缓存历史，已存 {{ prog?.done ?? 0 }} / {{ prog?.total || headRev || "…" }} 个版本</div>
      <div class="s">缓存好以后，这次搜索会自动在本机重新跑一遍。</div>
      <ProgressBar :value="pct" />
    </div>
  </div>
  <div v-else class="ah-offer" role="note">
    <DatabaseZap />
    <div>
      <div class="t">搜索要从服务器逐条取历史，所以慢</div>
      <div class="s">把这个工作副本的整段历史缓存到本机，以后搜索不用等。大约 {{ size }}。</div>
      <div class="b"><Btn variant="primary" size="xs" @click="access.buildCache(path, 'build', name)">缓存历史</Btn><Btn variant="ghost" size="xs" @click="access.offerDismissed[path] = true">这次不用</Btn></div>
    </div>
  </div>
</template>
