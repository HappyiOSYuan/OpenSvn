<script setup lang="ts">
import { Ban, Globe } from "lucide-vue-next";
import { computed } from "vue";
import { ACCESS_LABEL, type Cell } from "../../stores/server";

/** 一个权限格：显式 = 实底，跟随上级 = 只有字（handoff 5.x），改过的格子右上角橙点。 */
const props = defineProps<{ cell: Cell; changed?: boolean; ro?: boolean; open?: boolean; morph?: boolean }>();
const cls = computed(() => (props.cell.inh ? "inh" : props.cell.v === "rw" ? "rw" : props.cell.v === "r" ? "r" : "no"));
const label = computed(() => (props.cell.inh && props.cell.v === "" ? "无" : ACCESS_LABEL[props.cell.v]));
const title = computed(() => {
  const all = props.cell.global ? "，来自所有仓库的规则" : "";
  if (!props.cell.inh) return `这一行写明的规则${all}`;
  return props.cell.from ? `跟随 ${props.cell.from}：${ACCESS_LABEL[props.cell.v]}${all}` : "没有任何规则，默认无权限";
});
</script>

<template>
  <button type="button" :class="['cell', cls, { chg: changed, ro, 'open-pop': open, morph }]" :title="title" :tabindex="ro ? -1 : 0" :aria-label="`${label}${cell.global ? '，来自所有仓库' : ''}${changed ? '，已改动' : ''}`">
    <Globe v-if="cell.global" class="glob" /><Ban v-if="!cell.inh && cell.v === ''" />{{ label }}
  </button>
</template>
