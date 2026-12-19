<script setup lang="ts">
import { RefreshCw } from "lucide-vue-next";
import { computed, watch } from "vue";
import { useConflictStore } from "../../stores/conflict";
import Btn from "../ui/Btn.vue";
import ErrorState from "../ui/ErrorState.vue";
import Skeleton from "../ui/Skeleton.vue";
import ConflictBinary from "./ConflictBinary.vue";
import ConflictProp from "./ConflictProp.vue";
import ConflictText from "./ConflictText.vue";
import ConflictTree from "./ConflictTree.vue";

const props = defineProps<{
  path: string;
  file: string;
  name: string;
  dir: string;
  stat: { added: number; removed: number } | null;
  stamp: number;
}>();
const cf = useConflictStore();
const st = computed(() => cf.get(props.path, props.file));

watch(
  () => [props.path, props.file],
  () => void cf.load(props.path, props.file),
  { immediate: true },
);
</script>

<template>
  <div :key="`${path}:${file}`" class="cf-fill">
    <template v-if="!st || st.phase === 'loading'">
      <div class="cf-dh"><Skeleton shape="sq" /><div class="cf-dt"><Skeleton :w="180" /><br /><Skeleton class="soft" :w="210" style="margin-top: 7px" /></div></div>
      <div class="cf-chunks">
        <div v-for="i in 2" :key="i" class="ck" style="height: 150px; background: var(--paper-2)" />
      </div>
    </template>
    <ErrorState v-else-if="st.phase === 'error'" title="读取冲突内容失败" desc="没能读出这个文件的冲突内容，工作副本没有变化。" :detail="st.error?.message">
      <Btn @click="cf.load(path, file, true)"><RefreshCw class="ic" />重试</Btn>
    </ErrorState>
    <ConflictTree v-else-if="st.detail?.kind === 'tree'" :path="path" :file="file" :name="name" :dir="dir" :stat="stat" :stamp="stamp" />
    <ConflictProp v-else-if="st.detail?.kind === 'property'" :path="path" :file="file" :name="name" :dir="dir" :is-dir="st.detail.is_dir" />
    <ConflictBinary v-else-if="st.detail?.kind === 'binary'" :path="path" :file="file" :name="name" :dir="dir" />
    <ConflictText v-else :path="path" :file="file" :name="name" :dir="dir" />
  </div>
</template>
