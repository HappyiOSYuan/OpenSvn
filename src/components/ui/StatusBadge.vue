<script setup lang="ts">
import { computed } from "vue";

type Kind = "conflict" | "prop" | "modified" | "added" | "untracked" | "missing" | "deleted";
const props = defineProps<{ kind: Kind }>();

const META: Record<Kind, [string, string]> = {
  conflict: ["冲突", "C"],
  prop: ["属性列 C", "C"],
  modified: ["修改", "M"],
  added: ["新增", "A"],
  untracked: ["未跟踪", "?"],
  missing: ["缺失", "!"],
  deleted: ["删除", "D"],
};
const meta = computed(() => META[props.kind]);
</script>

<template>
  <span :class="['st', `st-${kind}`]" :title="meta[0]">{{ meta[1] }}</span>
</template>
