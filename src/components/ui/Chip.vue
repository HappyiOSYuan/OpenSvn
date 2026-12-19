<script setup lang="ts">
/** 列表筛选 chip（26 高、圆角 8）；glass 是历史页顶栏的筛选 chip（30 高、圆角 15、玻璃）。 */
defineProps<{ active?: boolean; tone?: "conflict"; count?: number | string; glass?: boolean }>();
</script>

<template>
  <button type="button" :class="['chip', { on: active, glass }, tone && `c-${tone}`]" :aria-pressed="active">
    <slot /><b v-if="count !== undefined">{{ count }}</b>
  </button>
</template>
