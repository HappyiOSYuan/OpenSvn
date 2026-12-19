<script setup lang="ts">
/** 空状态（handoff 3.12）：52x52 图标块 + 标题 + 说明 + 可选元信息 + 一个按钮。 */
defineProps<{ title: string; desc?: string; tone?: "ok" | "warn" | "err" }>();
</script>

<template>
  <div class="state-box">
    <div v-if="$slots.icon" :class="['state-ic', tone]"><slot name="icon" /></div>
    <h3 class="state-title">{{ title }}</h3>
    <p v-if="desc" class="state-desc">{{ desc }}</p>
    <div v-if="$slots.meta" style="margin: -4px 0 16px"><slot name="meta" /></div>
    <div v-if="$slots.default" class="state-acts"><slot /></div>
  </div>
</template>
