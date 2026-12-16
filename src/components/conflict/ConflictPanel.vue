<script setup lang="ts">
import { CircleAlert, RefreshCw } from "lucide-vue-next";
import { computed, watch } from "vue";
import { useConflictStore } from "../../stores/conflict";
import Btn from "../ui/Btn.vue";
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

const SK = [68, 82, 54, 76, 42, 88, 61, 49];
</script>

<template>
  <div :key="`${path}:${file}`" class="cf-wrap">
    <div v-if="!st || st.phase === 'loading'" class="cf-panel">
      <div class="dhead"><Skeleton shape="sq" /><Skeleton :w="180" /><Skeleton class="soft" :w="210" /></div>
      <div class="inline-body">
        <div v-for="(w, i) in SK" :key="i" class="sk-line"><Skeleton class="soft sk-ln" /><Skeleton :w="`${w}%`" :class="i % 2 ? 'soft' : ''" /></div>
      </div>
    </div>
    <div v-else-if="st.phase === 'error'" class="state-box compact">
      <div class="state-ic err"><CircleAlert class="ic lg tint-red" /></div>
      <div class="state-title">读取冲突内容失败</div>
      <pre class="state-code selectable">{{ st.error?.message }}</pre>
      <div class="state-acts"><Btn @click="cf.load(path, file, true)"><RefreshCw class="ic sm" />重试</Btn></div>
    </div>
    <ConflictTree v-else-if="st.detail?.kind === 'tree'" :path="path" :file="file" :name="name" :dir="dir" :stat="stat" :stamp="stamp" />
    <ConflictProp v-else-if="st.detail?.kind === 'property'" :path="path" :file="file" :name="name" :dir="dir" :is-dir="st.detail.is_dir" />
    <ConflictBinary v-else-if="st.detail?.kind === 'binary'" :path="path" :file="file" :name="name" :dir="dir" />
    <ConflictText v-else :path="path" :file="file" :name="name" :dir="dir" />
  </div>
</template>
